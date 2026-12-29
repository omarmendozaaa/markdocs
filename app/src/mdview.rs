//! Visor de Markdown: renderizado o como código, pintando solo lo visible.

use crate::picture::{Picture, Source};
use crate::theme::{Palette, Weight, font, pal};
use eframe::egui::{
    self, Color32, CursorIcon, Galley, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    text::{LayoutJob, TextFormat},
    text_selection::LabelSelectionState,
    vec2,
};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Default, Clone, PartialEq, Debug)]
struct Style {
    bold: bool,
    italic: bool,
    code: bool,
    strike: bool,
    link: Option<Arc<str>>,
}

type Spans = Vec<(String, Style)>;

#[derive(Debug)]
enum Kind {
    Text(Spans),
    Heading(u8, Spans),
    /// Línea de un bloque de código.
    Code(String),
    Row {
        table: usize,
        cells: Vec<Spans>,
        header: bool,
    },
    Image {
        src: String,
        alt: String,
    },
    Rule,
    /// Línea del `.md` sin interpretar.
    Raw(String),
}

#[derive(Debug)]
struct Item {
    kind: Kind,
    indent: f32,
    quote: u8,
    marker: String,
    /// Espacio antes y después.
    top: f32,
    gap: f32,
    height: Option<f32>,
}

/// Ancho natural y mínimo de cada columna de una tabla.
type Columns = Vec<(f32, f32)>;

pub struct MdView {
    items: Vec<Item>,
    tables: Vec<Columns>,
    width: f32,
    base: PathBuf,
    pictures: HashMap<usize, Picture>,
    pad: f32,
}

const INDENT: f32 = 22.0;
const CELL_X: f32 = 12.0;
const CELL_Y: f32 = 6.0;

fn plain(s: &Spans) -> String {
    s.iter().map(|(t, _)| t.as_str()).collect()
}

/// Ancho aproximado de un carácter a 13 puntos, algo por encima del real: el
/// documento se prepara en un hilo que no tiene acceso a las fuentes.
fn char_width(c: char) -> f32 {
    match c {
        'i' | 'l' | 'j' | 'í' | '.' | ',' | ':' | ';' | '\'' | '|' | '!' | 'I' => 4.0,
        ' ' | 'f' | 'r' | 't' | '(' | ')' | '-' | '/' => 5.5,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 12.5,
        '0'..='9' => 8.8,
        c if c.is_uppercase() => 9.8,
        c if c < '\u{2000}' => 8.2,
        _ => 13.5,
    }
}

/// Quita etiquetas y comentarios HTML; el motor solo deja marcas de imagen.
fn strip_html(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tag = &rest[i..];
        let (end, len) = if tag.starts_with("<!--") { (tag.find("-->"), 3) } else { (tag.find('>'), 1) };
        let Some(end) = end else { return out + tag };
        if tag[..end].trim_start_matches("<!--").trim() == "image" {
            out.push_str("[imagen omitida]");
        } else if tag[..end].to_lowercase().starts_with("<br") {
            out.push('\n');
        }
        rest = &tag[end + len..];
    }
    out + rest
}

#[derive(Default)]
struct Builder {
    items: Vec<Item>,
    tables: Vec<Columns>,
    spans: Spans,
    style: Style,
    lists: Vec<Option<u64>>,
    quote: u8,
    marker: String,
    cells: Vec<Spans>,
    image: Option<(String, String)>,
    code: Option<String>,
    in_table: bool,
}

impl Builder {
    fn text(&mut self, t: &str) {
        if let Some((_, alt)) = &mut self.image {
            alt.push_str(t);
        } else if !t.is_empty() {
            match self.spans.last_mut() {
                Some((s, st)) if *st == self.style => s.push_str(t),
                _ => self.spans.push((t.to_owned(), self.style.clone())),
            }
        }
    }

    fn push(&mut self, kind: Kind, gap: f32) {
        let indent = self.lists.len() as f32 * INDENT;
        let gap = if self.lists.is_empty() { gap } else { gap.min(5.0) };
        self.items.push(Item { kind, indent, quote: self.quote, marker: std::mem::take(&mut self.marker), top: 0.0, gap, height: None });
    }

    fn flush(&mut self) {
        let mut spans = std::mem::take(&mut self.spans);
        if let Some((t, _)) = spans.last_mut() {
            t.truncate(t.trim_end().len());
        }
        if !plain(&spans).trim().is_empty() {
            self.push(Kind::Text(spans), 14.0);
        }
    }

    fn event(&mut self, e: Event<'_>) {
        match e {
            Event::Start(tag) => match tag {
                Tag::Strong => self.style.bold = true,
                Tag::Emphasis => self.style.italic = true,
                Tag::Strikethrough => self.style.strike = true,
                Tag::Link { dest_url, .. } => self.style.link = Some(dest_url.as_ref().into()),
                Tag::Image { dest_url, .. } => self.image = Some((dest_url.into_string(), String::new())),
                Tag::List(start) => {
                    self.flush();
                    self.lists.push(start);
                }
                Tag::Item => {
                    self.marker = match self.lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}.", *n - 1)
                        }
                        _ => ["•", "◦", "▪"][(self.lists.len().max(1) - 1) % 3].into(),
                    }
                }
                Tag::BlockQuote(_) => {
                    self.flush();
                    self.quote += 1;
                }
                Tag::CodeBlock(_) => {
                    self.flush();
                    self.code = Some(String::new());
                }
                Tag::Table(cols) => {
                    self.flush();
                    self.in_table = true;
                    self.tables.push(vec![(0.0, 48.0); cols.len()]);
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Strong => self.style.bold = false,
                TagEnd::Emphasis => self.style.italic = false,
                TagEnd::Strikethrough => self.style.strike = false,
                TagEnd::Link => self.style.link = None,
                TagEnd::Image => {
                    let Some((src, alt)) = self.image.take() else { return };
                    let remote = src.starts_with("http:") || src.starts_with("https:");
                    // Dentro de una tabla no cabe, y las remotas no se
                    // descargan: abrir un documento no debe avisar a nadie.
                    if remote || self.in_table {
                        let alt = if alt.is_empty() { "imagen".into() } else { alt };
                        let before = self.style.clone();
                        if remote {
                            self.style.link = Some(src.into());
                        }
                        self.text(&format!("[{alt}]"));
                        self.style = before;
                    } else {
                        self.flush();
                        self.push(Kind::Image { src, alt }, 14.0);
                    }
                }
                TagEnd::Paragraph | TagEnd::HtmlBlock | TagEnd::Item => {
                    self.flush();
                    self.marker.clear();
                }
                TagEnd::Heading(level) => {
                    let spans = std::mem::take(&mut self.spans);
                    let n = level as u8;
                    let (top, gap) = [(24.0, 12.0), (12.0, 10.0), (8.0, 8.0)][(n as usize - 1).min(2)];
                    self.push(Kind::Heading(n, spans), gap);
                    if self.items.len() > 1
                        && let Some(i) = self.items.last_mut()
                    {
                        i.top = top;
                    }
                }
                TagEnd::List(_) => {
                    self.lists.pop();
                    if self.lists.is_empty()
                        && let Some(i) = self.items.last_mut()
                    {
                        i.gap = 14.0;
                    }
                }
                TagEnd::BlockQuote(_) => {
                    self.flush();
                    self.quote = self.quote.saturating_sub(1);
                }
                TagEnd::CodeBlock => {
                    let code = self.code.take().unwrap_or_default();
                    for l in code.trim_end_matches('\n').split('\n') {
                        self.push(Kind::Code(l.to_owned()), 0.0);
                    }
                    if let Some(i) = self.items.last_mut() {
                        i.gap = 14.0;
                    }
                }
                TagEnd::TableCell => {
                    let cell = std::mem::take(&mut self.spans);
                    let n = self.cells.len();
                    if let Some(c) = self.tables.last_mut().and_then(|t| t.get_mut(n)) {
                        let t = plain(&cell);
                        let w = |s: &str| s.chars().map(char_width).sum::<f32>() + 2.0 * CELL_X + 4.0;
                        c.0 = t.lines().map(w).fold(c.0, f32::max);
                        c.1 = t.split_whitespace().map(w).fold(c.1, f32::max).min(200.0);
                    }
                    self.cells.push(cell);
                }
                TagEnd::TableHead | TagEnd::TableRow => {
                    let cells = std::mem::take(&mut self.cells);
                    let table = self.tables.len() - 1;
                    self.push(Kind::Row { table, cells, header: tag == TagEnd::TableHead }, 0.0);
                }
                TagEnd::Table => {
                    if let Some(i) = self.items.last_mut() {
                        i.gap = 14.0;
                    }
                    self.in_table = false;
                }
                _ => {}
            },
            Event::Text(t) => match &mut self.code {
                Some(c) => c.push_str(&t),
                None => self.text(&t),
            },
            Event::Code(t) => {
                let was = std::mem::replace(&mut self.style.code, true);
                self.text(&t);
                self.style.code = was;
            }
            Event::InlineHtml(t) | Event::Html(t) => self.text(&strip_html(&t)),
            Event::SoftBreak => self.text(" "),
            Event::HardBreak => self.text("\n"),
            Event::Rule => {
                self.flush();
                self.push(Kind::Rule, 14.0);
            }
            Event::TaskListMarker(on) => self.text(if on { "☑ " } else { "☐ " }),
            Event::FootnoteReference(t) => self.text(&format!("[{t}]")),
            Event::InlineMath(t) | Event::DisplayMath(t) => self.text(&t),
        }
    }
}

impl MdView {
    pub fn rendered(md: &str, base: &Path) -> MdView {
        let mut b = Builder::default();
        for e in Parser::new_ext(md, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
            b.event(e);
        }
        b.flush();
        MdView { items: b.items, tables: b.tables, width: 0.0, base: base.to_owned(), pictures: HashMap::new(), pad: 32.0 }
    }

    pub fn source(md: &str) -> MdView {
        let items = md
            .lines()
            .map(|l| Item { kind: Kind::Raw(shorten(l)), indent: 0.0, quote: 0, marker: String::new(), top: 0.0, gap: 0.0, height: None })
            .collect();
        MdView { items, tables: Vec::new(), width: 0.0, base: PathBuf::new(), pictures: HashMap::new(), pad: 28.0 }
    }

    /// Dibuja la vista y devuelve el enlace web pulsado, si lo hay.
    pub fn ui(&mut self, ui: &mut Ui) -> Option<String> {
        let pad = self.pad;
        let avail = (ui.available_width() - 2.0 * pad - 6.0).max(120.0);
        if avail != self.width {
            self.width = avail;
            self.items.iter_mut().for_each(|i| i.height = None);
        }
        let columns: Vec<Vec<f32>> = self.tables.iter().map(|t| fit(t, avail)).collect();
        let widest = columns.iter().map(|c| c.iter().sum::<f32>()).fold(avail, f32::max);
        let mut clicked = None;
        ScrollArea::both().id_salt("markdown").auto_shrink(false).show_viewport(ui, |ui, view| {
            let origin = ui.min_rect().min;
            let mut y = 24.0;
            let mut settled = true;
            for n in 0..self.items.len() {
                let item = &self.items[n];
                let known = item.height;
                let h = known.unwrap_or_else(|| guess(&item.kind, avail - item.indent));
                y += item.top;
                let gap = item.gap;
                if y + h >= view.top() - 40.0 && y <= view.bottom() + 40.0 {
                    let at = origin + vec2(pad, y);
                    let real = self.item(ui, n, at, avail, &columns, &mut clicked);
                    settled &= known == Some(real);
                    self.items[n].height = Some(real);
                    y += real + gap;
                } else {
                    if matches!(self.items[n].kind, Kind::Image { .. }) {
                        self.pictures.remove(&n);
                    }
                    y += h + gap;
                }
            }
            ui.allocate_exact_size(vec2(widest + 2.0 * pad, y + 24.0), Sense::hover());
            if !settled {
                ui.ctx().request_repaint();
            }
        });
        clicked
    }

    fn item(&mut self, ui: &mut Ui, n: usize, at: Pos2, avail: f32, columns: &[Vec<f32>], clicked: &mut Option<String>) -> f32 {
        let p = pal(ui);
        let item = &self.items[n];
        let quote = item.quote as f32 * 16.0;
        let x = at + vec2(item.indent + quote, 0.0);
        let width = (avail - item.indent - quote).max(60.0);
        let id = ui.scope_id().with(("bloque", n));
        let color = if item.quote > 0 { p.text_2 } else { p.text };
        let mut show = |ui: &mut Ui, id, at, spans: &Spans, size, weight, width| {
            let g = layout(ui, spans, size, weight, color, width, p);
            paint(ui, id, at, g, spans, clicked)
        };
        let h = match &item.kind {
            Kind::Text(s) => show(ui, id, x, s, 14.0, Weight::Regular, width),
            Kind::Heading(1, s) => {
                let h = show(ui, id, x, s, 24.0, Weight::Bold, width) + 8.0;
                ui.painter().hline(at.x..=at.x + avail, x.y + h, Stroke::new(1.0, p.border));
                h + 1.0
            }
            Kind::Heading(level, s) => show(ui, id, x, s, if *level == 2 { 18.0 } else { 15.0 }, Weight::Semibold, width),
            Kind::Code(l) => {
                let is_code = |i: Option<&Item>| i.is_some_and(|i| matches!(i.kind, Kind::Code(_)));
                let first = n == 0 || !is_code(self.items.get(n - 1)) || self.items[n - 1].gap > 0.0;
                let last = item.gap > 0.0;
                let (t, b) = (if first { 10.0 } else { 0.0 }, if last { 10.0 } else { 0.0 });
                let spans = vec![(l.clone(), Style::default())];
                let g = layout(ui, &spans, 12.5, Weight::Mono, p.text, width - 28.0, p);
                let h = g.size().y.max(19.0) + t + b;
                let r = |on: bool| if on { 8 } else { 0 };
                let corners = egui::CornerRadius { nw: r(first), ne: r(first), sw: r(last), se: r(last) };
                ui.painter().rect_filled(Rect::from_min_size(x, vec2(width, h)), corners, p.bg);
                paint(ui, id, x + vec2(14.0, t), g, &spans, clicked);
                h
            }
            Kind::Raw(l) => {
                let trimmed = l.trim_start();
                let mark = marker_len(l);
                let color = if l.starts_with('#') && l.trim_start_matches('#').starts_with(' ') {
                    p.accent_text
                } else if trimmed.starts_with('|') {
                    p.slides
                } else {
                    p.text
                };
                let mut job = LayoutJob::default();
                job.wrap.max_width = width;
                let f = |color| TextFormat { font_id: font(13.0, Weight::Mono), color, line_height: Some(22.0), ..Default::default() };
                job.append(&l[..mark], 0.0, f(p.img));
                job.append(&l[mark..], 0.0, f(color));
                let g = ui.painter().layout_job(job);
                let h = g.size().y.max(22.0);
                paint(ui, id, x, g, &Vec::new(), clicked);
                h
            }
            Kind::Rule => {
                ui.painter().hline(x.x..=x.x + width, x.y + 4.0, Stroke::new(1.0, p.border_strong));
                9.0
            }
            Kind::Row { table, cells, header } => {
                let cols = &columns[*table];
                let weight = if *header { Weight::Semibold } else { Weight::Regular };
                let galleys: Vec<_> = cols
                    .iter()
                    .enumerate()
                    .map(|(c, w)| cells.get(c).map(|s| (s, layout(ui, s, 13.0, weight, color, w - 2.0 * CELL_X, p))))
                    .collect();
                let h = galleys.iter().flatten().map(|(_, g)| g.size().y).fold(18.0, f32::max) + 2.0 * CELL_Y;
                let mut left = x.x;
                for (c, (w, g)) in cols.iter().zip(galleys).enumerate() {
                    // Los bordes de celdas vecinas se superponen en 1 px.
                    let r = Rect::from_min_size(egui::pos2(left, x.y), vec2(w + 1.0, h + 1.0));
                    let fill = if *header { p.bg } else { Color32::TRANSPARENT };
                    ui.painter().rect(r, 0, fill, Stroke::new(1.0, p.border_strong), StrokeKind::Inside);
                    if let Some((s, g)) = g {
                        paint(ui, id.with(c), r.min + vec2(CELL_X, CELL_Y), g, s, clicked);
                    }
                    left += w;
                }
                h
            }
            Kind::Image { src, alt } => {
                let pic = self.pictures.entry(n).or_insert_with(|| match source(src, &self.base) {
                    Some(s) => Picture::load(ui.ctx(), s),
                    None => Picture::Failed,
                });
                match pic.poll(ui.ctx()) {
                    Picture::Ready(tex, size) => {
                        // Píxeles de la imagen = puntos en pantalla, sin pasar del ancho.
                        let k = (width / size.x).min(1.0).min(1200.0 / size.y);
                        let r = Rect::from_min_size(x, *size * k);
                        let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0));
                        ui.painter().image(tex.id(), r, uv, Color32::WHITE);
                        if !alt.is_empty() {
                            ui.interact(r, id, Sense::hover()).on_hover_text(alt);
                        }
                        r.height()
                    }
                    // La altura ya conocida evita saltos al volver a cargarla.
                    Picture::Loading(_) => item.height.unwrap_or(120.0),
                    Picture::Failed => {
                        let label = format!("[No se encontró la imagen: {}]", if src.starts_with("data:") { "incrustada" } else { src });
                        let spans = vec![(label, Style { italic: true, ..Default::default() })];
                        let g = layout(ui, &spans, 13.0, Weight::Italic, p.text_2, width, p);
                        paint(ui, id, x, g, &spans, clicked)
                    }
                }
            }
        };
        let item = &self.items[n];
        if !item.marker.is_empty() {
            let m = ui.painter().layout_no_wrap(item.marker.clone(), font(14.0, Weight::Regular), p.text_2);
            ui.painter().galley(x + vec2(-7.0 - m.size().x, (23.0 - m.size().y) / 2.0), m, p.text_2);
        }
        for q in 0..item.quote {
            let bar = Rect::from_min_size(at + vec2(item.indent + q as f32 * 16.0, 0.0), vec2(3.0, h + item.gap.min(8.0)));
            ui.painter().rect_filled(bar, 1, p.border_strong);
        }
        h
    }
}

fn source(src: &str, base: &Path) -> Option<Source> {
    if let Some(data) = src.strip_prefix("data:") {
        return data.split_once(";base64,").map(|(_, b)| Source::Base64(b.into()));
    }
    let path = percent_encoding::percent_decode_str(src).decode_utf8_lossy();
    Some(Source::File(base.join(path.as_ref())))
}

/// Las imágenes incrustadas harían ilegible la vista de código.
fn shorten(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(i) = rest.find("(data:image/") {
        let Some(end) = rest[i..].find(')') else { break };
        out.push_str(&rest[..i]);
        out.push_str(if end > 100 { "(data:image/…;base64,…)" } else { &rest[i..=i + end] });
        rest = &rest[i + end + 1..];
    }
    out + rest
}

/// Longitud del marcador de lista con que empieza la línea, o 0.
fn marker_len(l: &str) -> usize {
    let start = l.len() - l.trim_start().len();
    let t = &l[start..];
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    let mark = if digits > 0 && t[digits..].starts_with('.') {
        digits + 1
    } else if t.starts_with(['-', '*', '+']) {
        1
    } else {
        return 0;
    };
    if t[mark..].starts_with(' ') { start + mark + 1 } else { 0 }
}

/// Reparte el ancho disponible entre las columnas.
fn fit(cols: &Columns, avail: f32) -> Vec<f32> {
    let natural: f32 = cols.iter().map(|c| c.0.max(c.1)).sum();
    let min: f32 = cols.iter().map(|c| c.1).sum();
    let k = if natural <= min { 0.0 } else { ((avail - min) / (natural - min)).clamp(0.0, 1.0) };
    cols.iter().map(|c| (c.1 + (c.0.max(c.1) - c.1) * k).floor()).collect()
}

/// Altura aproximada de lo que aún no se ha dibujado.
fn guess(kind: &Kind, width: f32) -> f32 {
    let lines = |chars: usize, w: f32| (chars as f32 * w / width.max(60.0)).ceil().max(1.0);
    match kind {
        Kind::Text(s) => lines(plain(s).chars().count(), 7.0) * 23.0,
        Kind::Heading(1, _) => 40.0,
        Kind::Heading(..) => 26.0,
        Kind::Code(l) => lines(l.chars().count(), 7.5) * 19.0,
        Kind::Raw(l) => lines(l.chars().count(), 7.8) * 22.0,
        Kind::Row { .. } => 30.0,
        Kind::Image { .. } => 120.0,
        Kind::Rule => 9.0,
    }
}

fn layout(ui: &Ui, spans: &Spans, size: f32, weight: Weight, color: Color32, width: f32, p: &Palette) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let line = (size * if weight == Weight::Mono { 1.5 } else { 1.62 }).round();
    for (t, s) in spans {
        let w = match (s.code, s.bold, s.italic) {
            (true, ..) => Weight::Mono,
            (_, true, _) if weight == Weight::Regular => Weight::Semibold,
            (_, _, true) if weight == Weight::Regular => Weight::Italic,
            _ => weight,
        };
        let color = if s.link.is_some() { p.accent_text } else { color };
        let stroke = |on| if on { Stroke::new(1.0, color) } else { Stroke::NONE };
        let format = TextFormat {
            font_id: font(if s.code { size - 1.5 } else { size }, w),
            color,
            background: if s.code { p.bg } else { Color32::TRANSPARENT },
            // Negrita y cursiva a la vez: no hay fuente propia, se inclina.
            italics: s.italic && s.bold,
            underline: stroke(s.link.is_some()),
            strikethrough: stroke(s.strike),
            line_height: Some(line),
            ..Default::default()
        };
        job.append(t, 0.0, format);
    }
    ui.painter().layout_job(job)
}

/// Pinta texto seleccionable y atiende sus enlaces. Devuelve la altura.
fn paint(ui: &mut Ui, id: egui::Id, at: Pos2, galley: Arc<Galley>, spans: &Spans, clicked: &mut Option<String>) -> f32 {
    let size = galley.size();
    let rect = Rect::from_min_size(at, size);
    let mut r = ui.interact(rect, id, Sense::click_and_drag() - Sense::FOCUSABLE);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, galley.text()));
    let link = r.hover_pos().and_then(|pos| {
        let index = galley.cursor_from_pos(pos - at).index;
        let mut end = 0;
        spans.iter().find(|(t, _)| {
            end += t.chars().count();
            usize::from(index) < end
        })
    });
    if let Some(url) =
        link.and_then(|(_, s)| s.link.as_ref()).filter(|u| ["http://", "https://", "mailto:"].iter().any(|p| u.starts_with(p)))
    {
        r = r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(url.as_ref());
        if r.clicked() {
            *clicked = Some(url.to_string());
        }
    }
    LabelSelectionState::label_text_selection(ui, &r, at, galley, Color32::PLACEHOLDER, Stroke::NONE);
    size.y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(md: &str) -> Vec<String> {
        MdView::rendered(md, Path::new("/b"))
            .items
            .iter()
            .map(|i| match &i.kind {
                Kind::Text(s) => format!("{}{}|{}", " ".repeat((i.indent / INDENT) as usize), i.marker, plain(s)),
                Kind::Heading(n, s) => format!("h{n} {}", plain(s)),
                Kind::Code(l) => format!("code {l}"),
                Kind::Row { cells, header, .. } => {
                    format!("row{} {}", if *header { "h" } else { "" }, cells.iter().map(plain).collect::<Vec<_>>().join("/"))
                }
                Kind::Image { src, .. } => format!("img {src}"),
                Kind::Rule => "rule".into(),
                Kind::Raw(l) => l.clone(),
            })
            .collect()
    }

    #[test]
    fn blocks() {
        let md = "# T\n\nHola **mundo** `x`\n\n1. uno\n2. dos\n   - tres\n\n| a | b |\n|---|---|\n| 1 | x<br>y |\n\n```\nl1\n\nl2\n```\n\n![i](a%20b.png)\n\n<!-- image -->\n\n---\n";
        assert_eq!(
            kinds(md),
            [
                "h1 T",
                "|Hola mundo x",
                " 1.|uno",
                " 2.|dos",
                "  ◦|tres",
                "rowh a/b",
                "row 1/x\ny",
                "code l1",
                "code ",
                "code l2",
                "img a%20b.png",
                "|[imagen omitida]",
                "rule"
            ]
        );
    }

    #[test]
    fn remote_images_are_links_and_data_is_shortened() {
        assert_eq!(kinds("![foto](https://x.y/a.png)"), ["|[foto]"]);
        let l = format!("a ![](data:image/png;base64,{}) b", "A".repeat(200));
        assert_eq!(shorten(&l), "a ![](data:image/…;base64,…) b");
    }

    #[test]
    fn columns_fit() {
        assert_eq!(fit(&vec![(100.0, 50.0), (50.0, 48.0)], 400.0), [100.0, 50.0]);
        assert_eq!(fit(&vec![(1000.0, 100.0), (100.0, 100.0)], 400.0).iter().sum::<f32>(), 400.0);
        assert_eq!(fit(&vec![(300.0, 200.0); 3], 400.0), [200.0; 3]);
    }
}
