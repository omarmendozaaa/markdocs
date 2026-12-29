//! PowerPoint (.pptx): una sección por diapositiva, en orden de presentación.

use crate::doc::{Block, Doc, Fmt, Grid, Run, inline};
use crate::opc::{NodeExt, Package, Rel, parse};
use crate::{Ctx, Error};
use roxmltree::Node;
use std::collections::HashMap;

struct Slide<'d> {
    pkg: &'d mut Package,
    doc: &'d mut Doc,
    rels: HashMap<String, Rel>,
}

pub fn read(bytes: Vec<u8>, ctx: &Ctx) -> Result<Doc, Error> {
    let mut pkg = Package::open(bytes)?;
    let main = "ppt/presentation.xml";
    let xml = pkg.required(main)?;
    let rels = pkg.rels(main);
    let d = parse(&xml)?;
    let slides: Vec<String> = d
        .root()
        .find_all("sldId")
        .filter_map(|n| {
            let id = n.attributes().find(|a| a.name() == "id" && a.namespace().is_some())?.value();
            Some(rels.get(id)?.target.clone())
        })
        .collect();
    let mut doc = Doc::with_pages(slides.len());
    for (i, part) in slides.iter().enumerate() {
        ctx.page(i + 1, slides.len())?;
        let Some(xml) = pkg.text(part) else { continue };
        let rels = pkg.rels(part);
        let notes = rels.values().find(|r| r.kind == "notesSlide").map(|r| r.target.clone());
        let d = parse(&xml)?;
        if let Some(tree) = d.root_element().path("cSld/spTree") {
            let mut s = Slide { pkg: &mut pkg, doc: &mut doc, rels };
            // El título primero, aunque esté dibujado después.
            let titles: Vec<Node> = tree.find_all("sp").filter(|n| is_title(*n)).collect();
            for t in &titles {
                let level = if ph(*t).as_deref() == Some("ctrTitle") { 1 } else { 2 };
                let text = s.text(*t);
                s.doc.push(Block::Heading(level, text));
            }
            s.shapes(tree);
        }
        if let Some(text) = notes.and_then(|n| pkg.text(&n)).and_then(|x| notes_text(&x)) {
            doc.push(Block::Quote(format!("**Notas:** {text}")));
        }
    }
    Ok(doc)
}

fn notes_text(xml: &str) -> Option<String> {
    let d = parse(xml).ok()?;
    let sp = d.root().find_all("sp").find(|n| ph(*n).as_deref() == Some("body"))?;
    let lines: Vec<String> = sp
        .find_all("p")
        .map(|p| crate::doc::esc(p.find_all("t").map(|t| t.all_text()).collect::<String>().trim()))
        .filter(|t| !t.is_empty())
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Tipo de marcador de posición; `None` si la forma no lo es.
fn ph(sp: Node) -> Option<String> {
    let p = sp.children().find(|c| c.is_element() && c.tag_name().name().starts_with("nv"))?.path("nvPr/ph")?;
    Some(p.attr("type").unwrap_or("body").to_owned())
}

fn is_title(sp: Node) -> bool {
    matches!(ph(sp).as_deref(), Some("title" | "ctrTitle"))
}

impl Slide<'_> {
    fn shapes(&mut self, tree: Node) {
        for n in tree.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "grpSp" => self.shapes(n),
                "sp" if !is_title(n) => self.shape(n),
                "pic" => self.picture(n),
                "graphicFrame" => {
                    if let Some(t) = n.find_all("tbl").next() {
                        self.table(t);
                    }
                }
                "AlternateContent" => {
                    if let Some(c) = n.child("Choice").or(n.child("Fallback")) {
                        self.shapes(c);
                    }
                }
                _ => {}
            }
        }
    }

    fn picture(&mut self, n: Node) {
        let alt = n.path("nvPicPr/cNvPr").and_then(|c| c.attr("descr")).unwrap_or("").to_owned();
        let target = n.find_all("blip").next().and_then(|b| b.attr("embed")).and_then(|id| self.rels.get(id)).map(|r| r.target.clone());
        if let Some(b) = target.and_then(|t| self.pkg.bytes(&t)) {
            let m = self.doc.image(b, &alt);
            self.doc.para(m);
        }
    }

    fn shape(&mut self, sp: Node) {
        let kind = ph(sp);
        if matches!(kind.as_deref(), Some("sldNum" | "dt" | "ftr" | "hdr")) {
            return;
        }
        let Some(body) = sp.child("txBody") else { return };
        // El cuerpo de una diapositiva hereda viñetas del patrón.
        let inherits = matches!(kind.as_deref(), Some("body" | "obj"));
        let mut counters: Vec<u32> = Vec::new();
        for p in body.children().filter(|c| c.has_tag_name_local("p")) {
            let text = inline(&self.runs(p));
            if text.trim().is_empty() {
                continue;
            }
            let pr = p.child("pPr");
            let level: usize = pr.and_then(|p| p.attr("lvl")?.parse().ok()).unwrap_or(0);
            let has = |name: &str| pr.is_some_and(|p| p.child(name).is_some());
            counters.resize(level + 1, 0);
            if has("buAutoNum") {
                counters[level] += 1;
                self.doc.push(Block::Item { level, number: Some(counters[level]), text });
            } else if !has("buNone") && (has("buChar") || has("buBlip") || inherits) {
                counters[level] = 0;
                self.doc.push(Block::Item { level, number: None, text });
            } else {
                counters.clear();
                self.doc.para(text);
            }
        }
    }

    fn text(&self, sp: Node) -> String {
        sp.find_all("p")
            .map(|p| {
                inline(
                    &self
                        .runs(p)
                        .into_iter()
                        .map(|mut r| {
                            r.fmt.bold = false;
                            r.fmt.italic = false;
                            r
                        })
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn runs(&self, p: Node) -> Vec<Run> {
        let mut out = Vec::new();
        for n in p.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "r" | "fld" => {
                    let pr = n.child("rPr");
                    let on = |a: &str| pr.and_then(|p| p.attr(a)).is_some_and(|v| v == "1" || v == "true");
                    let link = pr.and_then(|p| p.child("hlinkClick")?.attr("id")).and_then(|id| self.rels.get(id));
                    out.push(Run {
                        text: n.child("t").map(|t| t.all_text()).unwrap_or_default(),
                        fmt: Fmt {
                            bold: on("b"),
                            italic: on("i"),
                            strike: pr.and_then(|p| p.attr("strike")).is_some_and(|v| v != "noStrike"),
                            link: link.filter(|r| r.kind == "hyperlink").map(|r| r.target.clone()),
                            ..Default::default()
                        },
                    });
                }
                "br" => out.push(Run { text: "  \n".into(), ..Default::default() }),
                _ => {}
            }
        }
        out
    }

    fn table(&mut self, t: Node) {
        let mut grid = Grid::default();
        for (i, r) in t.children().filter(|c| c.has_tag_name_local("tr")).enumerate() {
            grid.row(i);
            for c in r.children().filter(|c| c.has_tag_name_local("tc")) {
                if c.attr("hMerge").is_some() || c.attr("vMerge").is_some() {
                    continue;
                }
                let span = |a: &str| c.attr(a).and_then(|v| v.parse().ok()).unwrap_or(1);
                let text = c.find_all("p").map(|p| inline(&self.runs(p))).collect::<Vec<_>>().join(" ");
                grid.put(i, text, span("gridSpan"), span("rowSpan"));
            }
        }
        self.doc.push(Block::Table(grid.rows()));
    }
}
