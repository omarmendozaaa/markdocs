//! Word (.docx): títulos, listas numeradas, tablas, formato, imágenes, notas,
//! cuadros de texto y fórmulas.

use crate::Error;
use crate::doc::{Block, Doc, Fmt, Grid, Run, inline, one_line};
use crate::opc::{NodeExt, Package, Rel, parse};
use roxmltree::Node;
use std::collections::{BTreeMap, HashMap};

type N<'a, 'i> = Node<'a, 'i>;

#[derive(Default, Clone)]
struct Style {
    name: String,
    based_on: Option<String>,
    outline: Option<u8>,
    num: Option<(String, usize)>,
}

#[derive(Default, Clone)]
struct Level {
    fmt: String,
    text: String,
    start: u32,
}

struct Reader {
    pkg: Package,
    doc: Doc,
    styles: HashMap<String, Style>,
    /// numId → (abstractNumId, niveles)
    nums: HashMap<String, (String, Vec<Level>)>,
    counters: HashMap<String, Vec<Option<u32>>>,
    rels: HashMap<String, Rel>,
    notes: BTreeMap<String, String>,
    note_order: Vec<String>,
    titled: bool,
    /// Bloques de cuadros de texto, que se emiten tras su párrafo.
    floating: Vec<Block>,
}

pub fn read(bytes: Vec<u8>) -> Result<Doc, Error> {
    let mut pkg = Package::open(bytes)?;
    let main = pkg.rels("").into_values().find(|r| r.kind == "officeDocument").map_or("word/document.xml".into(), |r| r.target);
    let xml = pkg.required(&main)?;
    let rels = pkg.rels(&main);
    let part = |kind: &str| rels.values().find(|r| r.kind == kind).map(|r| r.target.clone());

    let mut r = Reader {
        styles: part("styles").and_then(|p| pkg.text(&p)).map(|x| read_styles(&x)).unwrap_or_default(),
        nums: part("numbering").and_then(|p| pkg.text(&p)).map(|x| read_numbering(&x)).unwrap_or_default(),
        counters: HashMap::new(),
        notes: BTreeMap::new(),
        note_order: Vec::new(),
        titled: false,
        floating: Vec::new(),
        doc: Doc::default(),
        rels: rels.clone(),
        pkg,
    };
    for kind in ["footnote", "endnote"] {
        let Some(p) = part(&format!("{kind}s")) else { continue };
        let Some(x) = r.pkg.text(&p) else { continue };
        r.rels = r.pkg.rels(&p);
        if let Ok(d) = parse(&x) {
            for n in d.descendants().filter(|n| n.has_tag_name_local(kind) && n.attr("type").is_none()) {
                let text: Vec<String> = n.find_all("p").map(|p| inline(&r.runs(p, false))).collect();
                r.notes.insert(format!("{kind}{}", n.attr("id").unwrap_or("")), one_line(&text.join(" ")));
            }
        }
    }
    r.rels = rels;

    let d = parse(&xml)?;
    let body = d.root_element().child("body").ok_or_else(|| Error::Corrupt("documento sin cuerpo".into()))?;
    r.titled = body.find_all("pStyle").any(|s| r.style_name(s.attr("val").unwrap_or("")) == "title");
    r.blocks(body);
    for (i, id) in std::mem::take(&mut r.note_order).iter().enumerate() {
        let text = r.notes.get(id).cloned().unwrap_or_default();
        r.doc.push(Block::Raw(format!("[^{}]: {text}", i + 1)));
    }
    let pages = r.pkg.text("docProps/app.xml").and_then(|x| parse(&x).ok()?.find_first_text("Pages")?.parse().ok());
    r.doc.pages = pages.unwrap_or(0);
    Ok(r.doc)
}

trait FirstText {
    fn find_first_text(&self, name: &'static str) -> Option<String>;
}

impl FirstText for roxmltree::Document<'_> {
    fn find_first_text(&self, name: &'static str) -> Option<String> {
        self.root().find_all(name).next().map(|n| n.all_text())
    }
}

fn read_styles(xml: &str) -> HashMap<String, Style> {
    let Ok(d) = parse(xml) else { return HashMap::new() };
    d.root()
        .find_all("style")
        .filter_map(|s| {
            let ppr = s.child("pPr");
            Some((
                s.attr("styleId")?.to_owned(),
                Style {
                    name: s.child("name").and_then(|n| n.attr("val")).unwrap_or("").to_lowercase(),
                    based_on: s.child("basedOn").and_then(|n| n.attr("val")).map(Into::into),
                    outline: ppr.and_then(|p| p.child("outlineLvl")?.attr("val")?.parse().ok()),
                    num: ppr.and_then(|p| num_pr(p)),
                },
            ))
        })
        .collect()
}

fn num_pr(ppr: N) -> Option<(String, usize)> {
    let n = ppr.child("numPr")?;
    let level = n.child("ilvl").and_then(|l| l.attr("val")?.parse().ok()).unwrap_or(0);
    Some((n.child("numId")?.attr("val")?.to_owned(), level))
}

fn read_numbering(xml: &str) -> HashMap<String, (String, Vec<Level>)> {
    let Ok(d) = parse(xml) else { return HashMap::new() };
    let mut abstracts: HashMap<String, Vec<Level>> = HashMap::new();
    for a in d.root().find_all("abstractNum") {
        let levels = a
            .children()
            .filter(|n| n.has_tag_name_local("lvl"))
            .map(|l| {
                let val = |n: &str| l.child(n).and_then(|c| c.attr("val")).unwrap_or("").to_owned();
                Level { fmt: val("numFmt"), text: val("lvlText"), start: val("start").parse().unwrap_or(1) }
            })
            .collect();
        abstracts.insert(a.attr("abstractNumId").unwrap_or("").into(), levels);
    }
    d.root()
        .find_all("num")
        .filter_map(|n| {
            let id = n.attr("numId")?.to_owned();
            let a = n.child("abstractNumId")?.attr("val")?.to_owned();
            let mut levels = abstracts.get(&a)?.clone();
            let mut key = a;
            for o in n.children().filter(|c| c.has_tag_name_local("lvlOverride")) {
                let i: usize = o.attr("ilvl")?.parse().ok()?;
                if let Some(s) = o.child("startOverride").and_then(|s| s.attr("val")?.parse().ok()) {
                    // Un inicio propio es una lista independiente.
                    key = format!("num{id}");
                    if let Some(l) = levels.get_mut(i) {
                        l.start = s;
                    }
                }
            }
            Some((id, (key, levels)))
        })
        .collect()
}

fn format_number(n: u32, fmt: &str) -> String {
    match fmt {
        "lowerLetter" | "upperLetter" => {
            let c = (b'a' + ((n.max(1) - 1) % 26) as u8) as char;
            let s = c.to_string().repeat(((n.max(1) - 1) / 26 + 1).min(10) as usize);
            if fmt == "upperLetter" { s.to_uppercase() } else { s }
        }
        "lowerRoman" | "upperRoman" => {
            let mut n = n.min(3999);
            let mut s = String::new();
            for (v, r) in [
                (1000, "m"),
                (900, "cm"),
                (500, "d"),
                (400, "cd"),
                (100, "c"),
                (90, "xc"),
                (50, "l"),
                (40, "xl"),
                (10, "x"),
                (9, "ix"),
                (5, "v"),
                (4, "iv"),
                (1, "i"),
            ] {
                while n >= v {
                    s.push_str(r);
                    n -= v;
                }
            }
            if fmt == "upperRoman" { s.to_uppercase() } else { s }
        }
        _ => n.to_string(),
    }
}

enum Kind {
    Heading(u8),
    Code,
    Quote,
    Normal,
}

impl Reader {
    fn style_name(&self, id: &str) -> &str {
        self.styles.get(id).map_or("", |s| s.name.as_str())
    }

    fn chain<'s>(&'s self, id: &str) -> impl Iterator<Item = &'s Style> {
        let mut next = self.styles.get(id);
        let mut hops = 0;
        std::iter::from_fn(move || {
            let s = next?;
            hops += 1;
            next = s.based_on.as_ref().filter(|_| hops < 20).and_then(|b| self.styles.get(b));
            Some(s)
        })
    }

    fn kind(&self, style: &str, ppr: Option<N>) -> Kind {
        let shift = self.titled as u8;
        for s in self.chain(style) {
            if s.name == "title" {
                return Kind::Heading(1);
            }
            if let Some(n) = s.name.strip_prefix("heading ").and_then(|n| n.trim().parse::<u8>().ok()) {
                return Kind::Heading((n + shift).clamp(1, 6));
            }
            if s.name.contains("source code") || s.name.contains("html preformatted") || s.name == "code" {
                return Kind::Code;
            }
            if s.name == "quote" || s.name == "intense quote" {
                return Kind::Quote;
            }
        }
        let outline =
            ppr.and_then(|p| p.child("outlineLvl")?.attr("val")?.parse::<u8>().ok()).or_else(|| self.chain(style).find_map(|s| s.outline));
        match outline {
            Some(l) if l < 9 => Kind::Heading((l + 1 + shift).clamp(1, 6)),
            _ => Kind::Normal,
        }
    }

    /// Avanza el contador de la lista y devuelve (formato, número, etiqueta).
    fn number(&mut self, num: &str, level: usize) -> Option<(String, u32, String)> {
        let (key, levels) = self.nums.get(num)?;
        let lvl = levels.get(level)?;
        let c = self.counters.entry(key.clone()).or_default();
        c.resize(c.len().max(level + 1), None);
        c.truncate(level + 1);
        let n = c[level].map_or(lvl.start, |n| n + 1);
        c[level] = Some(n);
        let mut label = lvl.text.clone();
        for (i, l) in levels.iter().enumerate().take(level + 1) {
            let v = c[i].unwrap_or(l.start);
            label = label.replace(&format!("%{}", i + 1), &format_number(v, &l.fmt));
        }
        Some((lvl.fmt.clone(), n, label))
    }

    fn blocks(&mut self, parent: N) {
        for n in parent.children().filter(N::is_element) {
            match n.tag_name().name() {
                "p" => self.paragraph(n),
                "tbl" => self.table(n),
                "sdt" => {
                    if let Some(c) = n.child("sdtContent") {
                        self.blocks(c);
                    }
                }
                "ins" | "moveTo" | "customXml" | "smartTag" => self.blocks(n),
                _ => {}
            }
            let floating = std::mem::take(&mut self.floating);
            floating.into_iter().for_each(|b| self.doc.push(b));
        }
    }

    fn paragraph(&mut self, p: N) {
        let ppr = p.child("pPr");
        let style = ppr.and_then(|p| p.child("pStyle")?.attr("val")).unwrap_or("").to_owned();
        let kind = self.kind(&style, ppr);
        let num = match ppr.and_then(num_pr) {
            Some(n) => Some(n),
            None => self.chain(&style).find_map(|s| s.num.clone()),
        }
        .filter(|(id, _)| id != "0");

        if let Kind::Code = kind {
            let text: String = self.runs(p, true).into_iter().map(|r| r.text).collect();
            if let Some(Block::Code(t)) = self.doc.blocks.last_mut() {
                t.push('\n');
                t.push_str(&text);
            } else {
                self.doc.push(Block::Code(text));
            }
            return;
        }
        let heading = matches!(kind, Kind::Heading(_));
        let text = inline(&self.runs(p, heading));
        if text.trim().is_empty() {
            return;
        }
        // «List Bullet 2» lleva el nivel en el nombre, no en la numeración.
        let depth = self.style_name(&style).strip_prefix("list ").and_then(|n| n.rsplit(' ').next()?.parse::<usize>().ok()).unwrap_or(1);
        let number = num.and_then(|(id, l)| self.number(&id, l).map(|n| (l.max(depth.saturating_sub(1)), n)));
        self.doc.push(match (kind, number) {
            (Kind::Heading(l), Some((_, (fmt, _, label)))) if fmt != "bullet" && !label.is_empty() => {
                Block::Heading(l, format!("{} {}", label.trim(), text.trim()))
            }
            (Kind::Heading(l), _) => Block::Heading(l, text),
            (Kind::Quote, _) => Block::Quote(text),
            (_, Some((level, (fmt, n, label)))) => match fmt.as_str() {
                "bullet" | "none" => Block::Item { level, number: None, text },
                "decimal" | "decimalZero" if label.matches(char::is_numeric).count() == n.to_string().len() => {
                    Block::Item { level, number: Some(n), text }
                }
                // Markdown no tiene listas a), i) ni 1.1: se conserva la etiqueta.
                _ => Block::Item { level, number: None, text: format!("{} {text}", label.trim()) },
            },
            _ => Block::Paragraph(text),
        });
    }

    /// `plain` ignora negrita y cursiva (títulos y código).
    fn runs(&mut self, p: N, plain: bool) -> Vec<Run> {
        let mut out = Vec::new();
        self.collect(p, &None, plain, &mut out);
        out
    }

    fn collect(&mut self, node: N, link: &Option<String>, plain: bool, out: &mut Vec<Run>) {
        for n in node.children().filter(N::is_element) {
            match n.tag_name().name() {
                "r" => self.run(n, link, plain, out),
                "hyperlink" => {
                    let url = n.attr("id").and_then(|id| self.rels.get(id)).map(|r| r.target.clone());
                    self.collect(n, &url.or_else(|| link.clone()), plain, out);
                }
                "oMath" => out.push(Run::raw(format!("${}$", math(n).trim()))),
                "oMathPara" => {
                    for m in n.children().filter(|c| c.has_tag_name_local("oMath")) {
                        out.push(Run::raw(format!("$${}$$", math(m).trim())));
                    }
                }
                "ins" | "moveTo" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" | "customXml" => self.collect(n, link, plain, out),
                _ => {}
            }
        }
    }

    fn run(&mut self, r: N, link: &Option<String>, plain: bool, out: &mut Vec<Run>) {
        let pr = r.child("rPr");
        let on = |name: &str| pr.and_then(|p| p.child(name)).is_some_and(|n| !matches!(n.attr("val"), Some("0" | "false" | "none")));
        if on("vanish") {
            return;
        }
        let fmt = Fmt {
            bold: !plain && on("b"),
            italic: !plain && on("i"),
            strike: on("strike") || on("dstrike"),
            link: link.clone(),
            ..Default::default()
        };
        let mut text = |t: &str| out.push(Run { text: t.into(), fmt: fmt.clone() });
        let mut extra = Vec::new();
        for n in r.children().filter(N::is_element) {
            match n.tag_name().name() {
                "t" => text(n.text().unwrap_or("")),
                "tab" => text(if plain { "\t" } else { " " }),
                "br" | "cr" if n.attr("type").is_none() => text(if plain { "\n" } else { "  \n" }),
                "noBreakHyphen" => text("-"),
                "sym" => text("•"),
                "footnoteReference" | "endnoteReference" => {
                    let kind = n.tag_name().name().trim_end_matches("Reference");
                    let id = format!("{kind}{}", n.attr("id").unwrap_or(""));
                    if self.notes.contains_key(&id) {
                        let i = self.note_order.iter().position(|x| *x == id).unwrap_or_else(|| {
                            self.note_order.push(id);
                            self.note_order.len() - 1
                        });
                        extra.push(Run::raw(format!("[^{}]", i + 1)));
                    }
                }
                "drawing" | "pict" | "object" => self.drawing(n, &mut extra),
                "AlternateContent" => {
                    // Las dos ramas describen el mismo objeto: basta una.
                    if let Some(c) = n.child("Choice").filter(|c| c.descendants().any(|d| is_media(&d))).or(n.child("Fallback")) {
                        self.drawing(c, &mut extra);
                    }
                }
                _ => {}
            }
        }
        out.append(&mut extra);
    }

    fn drawing(&mut self, n: N, out: &mut Vec<Run>) {
        let alt = n.find_all("docPr").next().and_then(|d| d.attr("descr")).unwrap_or("").to_owned();
        for m in n.descendants().filter(is_media) {
            if m.has_tag_name_local("txbxContent") {
                // Aislado para que sus bloques salgan después del párrafo.
                if m.ancestors().skip(1).take_while(|a| *a != n).any(|a| a.has_tag_name_local("txbxContent")) {
                    continue;
                }
                let main = std::mem::take(&mut self.doc.blocks);
                let pending = std::mem::take(&mut self.floating);
                self.blocks(m);
                let inner = std::mem::replace(&mut self.doc.blocks, main);
                self.floating = pending;
                self.floating.extend(inner);
            } else if !m.ancestors().take_while(|a| *a != n).any(|a| a.has_tag_name_local("txbxContent")) {
                let id = m.attr("embed").or_else(|| m.attr("id"));
                let bytes = id.and_then(|id| self.rels.get(id)).map(|r| r.target.clone()).and_then(|t| self.pkg.bytes(&t));
                if let Some(b) = bytes {
                    out.push(Run::raw(self.doc.image(b, &alt)));
                }
            }
        }
    }

    fn table(&mut self, t: N) {
        let rows: Vec<N> = rows_of(t);
        let cells = |r: N| -> usize { cells_of(r).len() };
        // Una tabla de una sola celda es un recuadro, no una tabla.
        if rows.len() == 1 && cells(rows[0]) == 1 {
            return self.blocks(cells_of(rows[0])[0]);
        }
        let mut grid = Grid::default();
        for (i, r) in rows.iter().enumerate() {
            grid.row(i);
            let skip = r.path("trPr/gridBefore").and_then(|g| g.attr("val")?.parse().ok()).unwrap_or(0);
            if skip > 0 {
                grid.put(i, String::new(), skip, 1);
            }
            for c in cells_of(*r) {
                let pr = c.child("tcPr");
                let span = pr.and_then(|p| p.child("gridSpan")?.attr("val")?.parse().ok()).unwrap_or(1);
                let merged = pr.and_then(|p| p.child("vMerge")).is_some_and(|m| m.attr("val") != Some("restart"));
                let text = match grid.above(i) {
                    Some(above) if merged => above,
                    _ => self.cell(c),
                };
                grid.put(i, text, span, 1);
            }
        }
        self.doc.push(Block::Table(grid.rows()));
    }

    fn cell(&mut self, c: N) -> String {
        let mut parts = Vec::new();
        for p in c.find_all("p").filter(|p| !p.ancestors().skip(1).take_while(|a| *a != c).any(|a| a.has_tag_name_local("txbxContent"))) {
            let t = inline(&self.runs(p, false));
            if !t.trim().is_empty() {
                parts.push(t);
            }
        }
        parts.join(" ")
    }
}

fn is_media(n: &N) -> bool {
    matches!(n.tag_name().name(), "blip" | "imagedata" | "txbxContent") && n.is_element()
}

fn unwrap_sdt<'a, 'i>(parent: N<'a, 'i>, name: &str, out: &mut Vec<N<'a, 'i>>) {
    for n in parent.children().filter(N::is_element) {
        match n.tag_name().name() {
            t if t == name => out.push(n),
            "sdt" | "sdtContent" | "ins" | "customXml" => unwrap_sdt(n, name, out),
            _ => {}
        }
    }
}

fn rows_of<'a, 'i>(t: N<'a, 'i>) -> Vec<N<'a, 'i>> {
    let mut v = Vec::new();
    unwrap_sdt(t, "tr", &mut v);
    v
}

fn cells_of<'a, 'i>(r: N<'a, 'i>) -> Vec<N<'a, 'i>> {
    let mut v = Vec::new();
    unwrap_sdt(r, "tc", &mut v);
    v
}

/// Fórmulas de Office (OMML) a LaTeX, para las construcciones habituales.
fn math(n: N) -> String {
    let arg = |name: &str| n.child(name).map(math).unwrap_or_default();
    let chr = |pr: &str, name: &str, default: &str| {
        n.child(pr).and_then(|p| p.child(name)).map_or(default.to_owned(), |c| c.attr("val").unwrap_or("").to_owned())
    };
    if !n.is_element() {
        return String::new();
    }
    match n.tag_name().name() {
        "t" => n.text().unwrap_or("").chars().map(latex_char).collect(),
        "f" => format!("\\frac{{{}}}{{{}}}", arg("num"), arg("den")),
        "sSup" => format!("{{{}}}^{{{}}}", arg("e"), arg("sup")),
        "sSub" => format!("{{{}}}_{{{}}}", arg("e"), arg("sub")),
        "sSubSup" => format!("{{{}}}_{{{}}}^{{{}}}", arg("e"), arg("sub"), arg("sup")),
        "rad" => match arg("deg") {
            d if d.trim().is_empty() => format!("\\sqrt{{{}}}", arg("e")),
            d => format!("\\sqrt[{d}]{{{}}}", arg("e")),
        },
        "nary" => {
            let op: String = chr("naryPr", "chr", "∫").chars().map(latex_char).collect();
            format!("{}_{{{}}}^{{{}}} {}", op.trim(), arg("sub"), arg("sup"), arg("e"))
        }
        "d" => {
            let inner: Vec<String> = n.children().filter(|c| c.has_tag_name_local("e")).map(math).collect();
            let brace = |s: String| match s.as_str() {
                "{" | "}" => format!("\\{s}"),
                "" => ".".into(),
                _ => s,
            };
            format!("\\left{}{}\\right{}", brace(chr("dPr", "begChr", "(")), inner.join(", "), brace(chr("dPr", "endChr", ")")))
        }
        "func" => format!("\\operatorname{{{}}} {}", arg("fName").trim(), arg("e")),
        "bar" => format!("\\overline{{{}}}", arg("e")),
        "m" => {
            let rows: Vec<String> = n
                .children()
                .filter(|c| c.has_tag_name_local("mr"))
                .map(|r| r.children().filter(|c| c.has_tag_name_local("e")).map(math).collect::<Vec<_>>().join(" & "))
                .collect();
            format!("\\begin{{matrix}} {} \\end{{matrix}}", rows.join(" \\\\ "))
        }
        name if name.ends_with("Pr") => String::new(),
        _ => n.children().map(math).collect(),
    }
}

fn latex_char(c: char) -> String {
    let s = match c {
        '∑' => "\\sum",
        '∏' => "\\prod",
        '∫' => "\\int",
        '√' => "\\surd",
        '∞' => "\\infty",
        '≤' => "\\leq",
        '≥' => "\\geq",
        '≠' => "\\neq",
        '≈' => "\\approx",
        '×' => "\\times",
        '·' => "\\cdot",
        '±' => "\\pm",
        '→' => "\\to",
        '∈' => "\\in",
        '∂' => "\\partial",
        'α' => "\\alpha",
        'β' => "\\beta",
        'γ' => "\\gamma",
        'δ' => "\\delta",
        'ε' => "\\epsilon",
        'θ' => "\\theta",
        'λ' => "\\lambda",
        'μ' => "\\mu",
        'π' => "\\pi",
        'ρ' => "\\rho",
        'σ' => "\\sigma",
        'φ' => "\\phi",
        'ω' => "\\omega",
        'Δ' => "\\Delta",
        'Σ' => "\\Sigma",
        'Ω' => "\\Omega",
        '%' => return "\\%".into(),
        '&' => return "\\&".into(),
        '#' => return "\\#".into(),
        _ => return c.into(),
    };
    format!("{s} ")
}
