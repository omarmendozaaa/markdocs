//! HTML (y los capítulos de un EPUB) a bloques.

use crate::doc::{Block, Doc, Fmt, Grid, Run, inline};
use crate::{Error, text};
use base64::Engine as _;
use scraper::{ElementRef, Html, Node};
use std::path::Path;

/// Más allá de esto el anidamiento es basura; se conserva solo su texto.
const MAX_DEPTH: usize = 400;

pub fn read_file(bytes: &[u8], path: &Path) -> Result<Doc, Error> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]).to_lowercase();
    let charset = head
        .split("charset=")
        .nth(1)
        .map(|s| s.trim_start_matches(['"', '\'']).split(['"', '\'', '>', ' ', ';', '/']).next().unwrap_or(""));
    let mut doc = Doc::default();
    append(&mut doc, &text::decode(bytes, charset), &|url| text::sibling(path, url));
    Ok(doc)
}

pub fn append(doc: &mut Doc, src: &str, load: &dyn Fn(&str) -> Option<Vec<u8>>) {
    let html = Html::parse_document(src);
    let mut w = Walker { doc, load, runs: Vec::new(), list: Vec::new(), lead: None };
    w.children(html.root_element(), &Fmt::default(), 0);
    w.flush();
}

struct Walker<'a> {
    doc: &'a mut Doc,
    load: &'a dyn Fn(&str) -> Option<Vec<u8>>,
    runs: Vec<Run>,
    /// Listas abiertas: siguiente número, o `None` si son viñetas.
    list: Vec<Option<u32>>,
    /// Elemento de lista cuyo texto aún no se ha emitido.
    lead: Option<(usize, Option<u32>)>,
}

impl Walker<'_> {
    fn flush(&mut self) {
        let t = squeeze(&inline(&std::mem::take(&mut self.runs)));
        if t.is_empty() {
            return;
        }
        match self.lead.take() {
            Some((level, number)) => self.doc.push(Block::Item { level, number, text: t }),
            None => {
                // Un segundo párrafo dentro del mismo elemento de lista.
                if !self.list.is_empty()
                    && let Some(Block::Item { text, .. }) = self.doc.blocks.last_mut()
                {
                    text.push_str("\n\n");
                    text.push_str(&t);
                } else {
                    self.doc.para(t);
                }
            }
        }
    }

    fn children(&mut self, el: ElementRef, fmt: &Fmt, depth: usize) {
        for n in el.children() {
            match n.value() {
                Node::Text(t) => self.runs.push(Run { text: collapse(t), fmt: fmt.clone() }),
                Node::Element(_) => {
                    if let Some(e) = ElementRef::wrap(n) {
                        self.element(e, fmt, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }

    fn text_of(&mut self, el: ElementRef, fmt: &Fmt, depth: usize) -> String {
        let saved = std::mem::take(&mut self.runs);
        let blocks = std::mem::take(&mut self.doc.blocks);
        let list = std::mem::take(&mut self.list);
        let lead = self.lead.take();
        self.children(el, fmt, depth);
        self.flush();
        let inner = std::mem::replace(&mut self.doc.blocks, blocks);
        self.runs = saved;
        self.list = list;
        self.lead = lead;
        let parts: Vec<String> = inner
            .into_iter()
            .map(|b| match b {
                Block::Heading(_, t) | Block::Paragraph(t) | Block::Quote(t) | Block::Raw(t) => t,
                Block::Item { number, text, .. } => number.map_or(format!("- {text}"), |n| format!("{n}. {text}")),
                Block::Code(t) => format!("`{}`", t.replace('`', "'")),
                Block::Table(rows) => rows.iter().map(|r| r.join(" ")).collect::<Vec<_>>().join(" "),
                Block::Rule => String::new(),
            })
            .collect();
        parts.join(" ")
    }

    fn element(&mut self, e: ElementRef, fmt: &Fmt, depth: usize) {
        let tag = e.value().name();
        let attr = |n: &str| e.value().attr(n);
        if attr("hidden").is_some() || attr("aria-hidden") == Some("true") && tag != "svg" && e.text().next().is_none() {
            return;
        }
        if depth > MAX_DEPTH {
            self.runs.push(Run { text: collapse(&e.text().collect::<String>()), fmt: fmt.clone() });
            return;
        }
        let with = |f: &dyn Fn(&mut Fmt)| {
            let mut n = fmt.clone();
            f(&mut n);
            n
        };
        match tag {
            "head" | "script" | "style" | "noscript" | "template" | "svg" | "nav" | "iframe" | "object" | "select" | "button" | "input"
            | "textarea" => {}
            "b" | "strong" => self.children(e, &with(&|f| f.bold = true), depth),
            "i" | "em" | "cite" | "var" => self.children(e, &with(&|f| f.italic = true), depth),
            "s" | "del" | "strike" => self.children(e, &with(&|f| f.strike = true), depth),
            "code" | "kbd" | "samp" | "tt" => self.children(e, &with(&|f| f.code = true), depth),
            "a" => {
                let url = attr("href")
                    .map(str::trim)
                    .filter(|u| !u.is_empty() && !u.starts_with('#') && !u.to_lowercase().starts_with("javascript:"));
                self.children(e, &with(&|f| f.link = url.map(Into::into)), depth);
            }
            "br" => self.runs.push(Run { text: "  \n".into(), fmt: fmt.clone() }),
            "img" => {
                let alt = attr("alt").unwrap_or("");
                if let Some(m) = attr("src").and_then(|s| self.image(s.trim(), alt)) {
                    self.runs.push(Run::raw(m));
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                let t = self.text_of(e, &Fmt::default(), depth);
                self.doc.push(Block::Heading(tag.as_bytes()[1] - b'0', t));
            }
            "hr" => {
                self.flush();
                self.doc.push(Block::Rule);
            }
            "pre" => {
                self.flush();
                let t: String = e.text().collect();
                self.doc.push(Block::Code(t));
            }
            "blockquote" => {
                self.flush();
                let start = self.doc.blocks.len();
                let list = std::mem::take(&mut self.list);
                self.children(e, fmt, depth);
                self.flush();
                self.list = list;
                // Los párrafos se citan; el resto de bloques se conserva.
                for b in &mut self.doc.blocks[start..] {
                    if let Block::Paragraph(t) = b {
                        *b = Block::Quote(std::mem::take(t));
                    }
                }
            }
            "ul" | "ol" | "menu" => {
                self.flush();
                let start = attr("start").and_then(|s| s.parse().ok()).unwrap_or(1);
                self.list.push((tag == "ol").then_some(start));
                self.children(e, fmt, depth);
                self.flush();
                self.lead = None;
                self.list.pop();
            }
            "li" => {
                self.flush();
                let level = self.list.len().saturating_sub(1);
                let number = self.list.last_mut().and_then(|n| {
                    let v = (*n)?;
                    *n = Some(v + 1);
                    Some(v)
                });
                self.lead = Some((level, number));
                self.children(e, fmt, depth);
                self.flush();
                self.lead = None;
            }
            "dt" => {
                self.flush();
                self.children(e, &with(&|f| f.bold = true), depth);
                self.flush();
            }
            "table" => {
                self.flush();
                self.table(e, fmt, depth);
            }
            "address" | "article" | "aside" | "body" | "center" | "dd" | "details" | "div" | "dl" | "fieldset" | "figcaption"
            | "figure" | "footer" | "form" | "header" | "html" | "main" | "p" | "section" | "summary" | "tr" | "td" | "th" | "tbody"
            | "caption" => {
                self.flush();
                self.children(e, fmt, depth);
                self.flush();
            }
            _ => self.children(e, fmt, depth),
        }
    }

    fn table(&mut self, t: ElementRef, fmt: &Fmt, depth: usize) {
        let nested = t.descendants().skip(1).any(|n| n.value().as_element().is_some_and(|e| e.name() == "table"));
        let rows: Vec<ElementRef> = t
            .children()
            .filter_map(ElementRef::wrap)
            .flat_map(|e| {
                if e.value().name() == "tr" {
                    vec![e]
                } else {
                    e.children().filter_map(ElementRef::wrap).filter(|r| r.value().name() == "tr").collect()
                }
            })
            .collect();
        let cells = |r: ElementRef<'_>| -> usize {
            r.children().filter_map(ElementRef::wrap).filter(|c| matches!(c.value().name(), "td" | "th")).count()
        };
        // Tablas de maquetación: contienen otras tablas o tienen una sola columna.
        if nested || rows.iter().all(|r| cells(*r) <= 1) {
            return self.children(t, fmt, depth);
        }
        if let Some(c) = t.children().filter_map(ElementRef::wrap).find(|e| e.value().name() == "caption") {
            let text = self.text_of(c, fmt, depth);
            self.doc.para(text);
        }
        let mut grid = Grid::default();
        for (i, r) in rows.iter().enumerate() {
            grid.row(i);
            for c in r.children().filter_map(ElementRef::wrap).filter(|c| matches!(c.value().name(), "td" | "th")) {
                let span = |a: &str| c.value().attr(a).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                let rowspan = span("rowspan").clamp(1, rows.len() - i);
                let text = self.text_of(c, &Fmt::default(), depth);
                grid.put(i, text, span("colspan"), rowspan);
            }
        }
        self.doc.push(Block::Table(grid.rows()));
    }

    fn image(&mut self, src: &str, alt: &str) -> Option<String> {
        if let Some(data) = src.strip_prefix("data:") {
            let (head, body) = data.split_once(',')?;
            let bytes = if head.ends_with(";base64") {
                let clean: String = body.chars().filter(|c| !c.is_whitespace()).collect();
                base64::engine::general_purpose::STANDARD.decode(clean).ok()?
            } else {
                text::unquote(body).into_bytes()
            };
            return Some(self.doc.image(bytes, alt));
        }
        if text::is_remote(src) {
            return Some(self.doc.remote_image(src, alt));
        }
        (self.load)(src).map(|b| self.doc.image(b, alt))
    }
}

/// Espacios HTML: cualquier secuencia equivale a uno.
fn collapse(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut space = false;
    for c in t.chars() {
        if c.is_ascii_whitespace() {
            space = true;
        } else {
            if std::mem::take(&mut space) {
                out.push(' ');
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

/// Limpia los espacios que quedan entre tramos, respetando los `<br>`.
fn squeeze(t: &str) -> String {
    let lines: Vec<String> = t.split("  \n").map(crate::doc::one_line).collect();
    let end = lines.iter().rposition(|l| !l.is_empty()).map_or(0, |i| i + 1);
    let start = lines.iter().position(|l| !l.is_empty()).unwrap_or(0).min(end);
    lines[start..end].join("  \n")
}
