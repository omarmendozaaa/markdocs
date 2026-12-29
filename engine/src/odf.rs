//! OpenDocument de texto (.odt) y presentaciones (.odp).

use crate::doc::{Block, Doc, Fmt, Grid, Run, inline};
use crate::opc::{NodeExt, Package, parse};
use crate::{Error, text};
use roxmltree::Node;
use std::collections::HashMap;

struct Reader {
    pkg: Package,
    doc: Doc,
    formats: HashMap<String, Fmt>,
    parents: HashMap<String, String>,
    /// Estilo de lista → qué niveles son numerados.
    ordered: HashMap<String, Vec<bool>>,
    titled: bool,
    notes: Vec<String>,
}

pub fn read(bytes: Vec<u8>) -> Result<Doc, Error> {
    let mut pkg = Package::open(bytes)?;
    if pkg.text("META-INF/manifest.xml").is_some_and(|m| m.contains("encryption-data")) {
        return Err(Error::Password);
    }
    let xml = pkg.required("content.xml")?;
    let styles = pkg.text("styles.xml").unwrap_or_default();
    let mut r = Reader {
        pkg,
        doc: Doc::default(),
        formats: HashMap::new(),
        parents: HashMap::new(),
        ordered: HashMap::new(),
        titled: false,
        notes: Vec::new(),
    };
    if let Ok(s) = parse(&styles) {
        r.styles(s.root());
    }
    let d = parse(&xml)?;
    r.styles(d.root());
    let body = d.root_element().child("body").ok_or_else(|| Error::Corrupt("documento sin cuerpo".into()))?;
    if let Some(p) = body.child("presentation") {
        for page in p.children().filter(|n| n.has_tag_name_local("page")) {
            r.doc.pages += 1;
            r.slide(page);
        }
    } else if let Some(t) = body.child("text") {
        r.titled = t.find_all("p").any(|p| r.is_title(p));
        r.blocks(t, 0);
    }
    for (i, n) in std::mem::take(&mut r.notes).into_iter().enumerate() {
        r.doc.push(Block::Raw(format!("[^{}]: {n}", i + 1)));
    }
    Ok(r.doc)
}

impl Reader {
    fn styles(&mut self, root: Node) {
        for s in root.find_all("style") {
            let Some(name) = s.attr("name") else { continue };
            if let Some(p) = s.attr("parent-style-name") {
                self.parents.insert(name.into(), p.into());
            }
            if let Some(t) = s.child("text-properties") {
                let fmt = Fmt {
                    bold: t.attr("font-weight").is_some_and(|w| w == "bold" || w.parse::<u32>().is_ok_and(|w| w >= 600)),
                    italic: t.attr("font-style").is_some_and(|v| v == "italic" || v == "oblique"),
                    strike: t.attr("text-line-through-style").is_some_and(|v| v != "none"),
                    ..Default::default()
                };
                self.formats.insert(name.into(), fmt);
            }
        }
        for l in root.find_all("list-style") {
            let Some(name) = l.attr("name") else { continue };
            let levels = l.children().filter(Node::is_element).map(|n| n.has_tag_name_local("list-level-style-number")).collect();
            self.ordered.insert(name.into(), levels);
        }
    }

    fn style_is(&self, n: Node, wanted: &str) -> bool {
        let mut name = n.attr("style-name").unwrap_or("").to_owned();
        for _ in 0..20 {
            if name == wanted {
                return true;
            }
            match self.parents.get(&name) {
                Some(p) => name = p.clone(),
                None => break,
            }
        }
        false
    }

    fn is_title(&self, n: Node) -> bool {
        self.style_is(n, "Title")
    }

    fn slide(&mut self, page: Node) {
        for f in page.children().filter(Node::is_element) {
            match f.attr("class") {
                Some("title") => {
                    let t = f.find_all("p").map(|p| self.text(p, true)).collect::<Vec<_>>().join(" ");
                    self.doc.push(Block::Heading(2, t));
                }
                Some("notes") => {}
                _ if f.has_tag_name_local("notes") => {
                    let t: Vec<String> = f
                        .find_all("text-box")
                        .flat_map(|b| b.find_all("p").collect::<Vec<_>>())
                        .map(|p| self.text(p, false))
                        .filter(|t| !t.trim().is_empty())
                        .collect();
                    if !t.is_empty() {
                        self.doc.push(Block::Quote(format!("**Notas:** {}", t.join("\n"))));
                    }
                }
                _ => self.frame(f),
            }
        }
    }

    /// Marcos, grupos y formas sueltas de una página.
    fn frame(&mut self, n: Node) {
        match n.tag_name().name() {
            "frame" => {
                if let Some(t) = n.child("table") {
                    self.table(t);
                } else if let Some(b) = n.child("text-box") {
                    self.blocks(b, 0);
                } else if let Some(m) = self.image(n) {
                    self.doc.para(m);
                }
            }
            "g" => n.children().filter(Node::is_element).for_each(|c| self.frame(c)),
            _ => self.blocks(n, 0),
        }
    }

    fn image(&mut self, frame: Node) -> Option<String> {
        let alt = frame.child("desc").or(frame.child("title")).map(|d| d.all_text()).unwrap_or_default();
        for i in frame.children().filter(|c| c.has_tag_name_local("image")) {
            let href = i.attr("href").unwrap_or("");
            if text::is_remote(href) {
                return Some(self.doc.remote_image(href, &alt));
            }
            if let Some(b) = self.pkg.bytes(href.trim_start_matches("./")) {
                return Some(self.doc.image(b, &alt));
            }
        }
        None
    }

    fn blocks(&mut self, parent: Node, depth: usize) {
        for n in parent.children().filter(Node::is_element) {
            match n.tag_name().name() {
                "h" => {
                    let level: u8 = n.attr("outline-level").and_then(|l| l.parse().ok()).unwrap_or(1);
                    let t = self.text(n, true);
                    self.doc.push(Block::Heading(level.saturating_add(self.titled as u8).clamp(1, 6), t));
                }
                "p" if self.is_title(n) => {
                    let t = self.text(n, true);
                    self.doc.push(Block::Heading(1, t));
                }
                "p" => {
                    let quote = self.style_is(n, "Quotations");
                    let code = self.style_is(n, "Preformatted_20_Text");
                    if code {
                        let line: String = self.runs(n, true).into_iter().map(|r| r.text).collect();
                        match self.doc.blocks.last_mut() {
                            Some(Block::Code(t)) => *t = format!("{t}\n{line}"),
                            _ => self.doc.push(Block::Code(line)),
                        }
                        continue;
                    }
                    let t = self.text(n, false);
                    self.doc.push(if quote { Block::Quote(t) } else { Block::Paragraph(t) });
                    self.boxes(n, depth);
                }
                "list" => self.list(n, 0, None),
                "table" => self.table(n),
                "frame" | "g" => self.frame(n),
                "section" | "index-body" | "index-title" if depth < 100 => self.blocks(n, depth + 1),
                "table-of-content" | "tracked-changes" => {}
                _ => {}
            }
        }
    }

    /// Cuadros de texto anclados dentro de un párrafo.
    fn boxes(&mut self, p: Node, depth: usize) {
        if depth > 20 {
            return;
        }
        let boxes: Vec<Node> = p
            .find_all("text-box")
            .filter(|b| !b.ancestors().skip(1).take_while(|a| *a != p).any(|a| a.has_tag_name_local("text-box")))
            .collect();
        for b in boxes {
            self.blocks(b, depth + 1);
        }
    }

    fn list(&mut self, l: Node, level: usize, style: Option<&str>) {
        let style = l.attr("style-name").or(style);
        let ordered = style.and_then(|s| self.ordered.get(s)).and_then(|v| v.get(level)).copied().unwrap_or(false);
        let mut n = 0;
        for item in l.children().filter(|c| c.has_tag_name_local("list-item") || c.has_tag_name_local("list-header")) {
            n = item.attr("start-value").and_then(|v| v.parse().ok()).unwrap_or(n + 1);
            let mut first = true;
            for c in item.children().filter(Node::is_element) {
                match c.tag_name().name() {
                    "list" => self.list(c, level + 1, style),
                    "p" | "h" => {
                        let text = self.text(c, false);
                        if std::mem::take(&mut first) {
                            self.doc.push(Block::Item { level, number: ordered.then_some(n), text });
                        } else if let Some(Block::Item { text: t, .. }) = self.doc.blocks.last_mut() {
                            t.push_str("\n\n");
                            t.push_str(&text);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn table(&mut self, t: Node) {
        let mut grid = Grid::default();
        let mut i = 0;
        for r in t.find_all("table-row").filter(|r| r.ancestors().skip(1).find(|a| a.has_tag_name_local("table")) == Some(t)) {
            grid.row(i);
            for c in r.children().filter(|c| c.has_tag_name_local("table-cell")) {
                let num = |a: &str| c.attr(a).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                let text = c.find_all("p").map(|p| self.text(p, false)).filter(|t| !t.trim().is_empty()).collect::<Vec<_>>().join(" ");
                let repeat = if text.is_empty() { num("number-columns-repeated").min(50) } else { num("number-columns-repeated").min(200) };
                for _ in 0..repeat {
                    grid.put(i, text.clone(), num("number-columns-spanned"), num("number-rows-spanned"));
                }
            }
            i += 1;
        }
        self.doc.push(Block::Table(grid.rows()));
    }

    fn text(&mut self, n: Node, plain: bool) -> String {
        inline(&self.runs(n, plain))
    }

    fn runs(&mut self, n: Node, plain: bool) -> Vec<Run> {
        let mut out = Vec::new();
        self.collect(n, &Fmt::default(), plain, &mut out);
        out
    }

    fn collect(&mut self, node: Node, fmt: &Fmt, plain: bool, out: &mut Vec<Run>) {
        for n in node.children() {
            let mut push = |t: String| out.push(Run { text: t, fmt: fmt.clone() });
            if n.is_text() {
                push(n.text().unwrap_or("").split(['\n', '\r', '\t']).collect::<Vec<_>>().join(" "));
                continue;
            }
            match n.tag_name().name() {
                "s" => push(" ".repeat(n.attr("c").and_then(|c| c.parse().ok()).unwrap_or(1).min(100))),
                "tab" => push(" ".into()),
                "line-break" => push(if plain { " " } else { "  \n" }.into()),
                "span" => {
                    let s = n.attr("style-name").and_then(|s| self.formats.get(s)).cloned().unwrap_or_default();
                    let f = Fmt {
                        bold: !plain && (fmt.bold || s.bold),
                        italic: !plain && (fmt.italic || s.italic),
                        strike: fmt.strike || s.strike,
                        ..fmt.clone()
                    };
                    self.collect(n, &f, plain, out);
                }
                "a" => {
                    let link = n.attr("href").filter(|h| !h.starts_with('#')).map(Into::into);
                    self.collect(n, &Fmt { link, ..fmt.clone() }, plain, out);
                }
                "note" => {
                    if let Some(b) = n.child("note-body") {
                        let t = b.find_all("p").map(|p| self.text(p, false)).collect::<Vec<_>>().join(" ");
                        self.notes.push(crate::doc::one_line(&t));
                        out.push(Run::raw(format!("[^{}]", self.notes.len())));
                    }
                }
                "frame" => {
                    if let Some(m) = self.image(n) {
                        out.push(Run::raw(m));
                    }
                }
                "page-number" | "annotation" | "annotation-end" | "text-box" | "change" | "change-start" | "change-end" => {}
                _ => self.collect(n, fmt, plain, out),
            }
        }
    }
}
