//! Lee una página PDF como palabras, líneas de dibujo e imágenes con posición.
//! Coordenadas en puntos con el origen arriba a la izquierda.

use hayro::hayro_interpret::font::{Glyph, GlyphRun, StandardFont};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, Paint,
    SoftMask, TransformExt, interpret_page,
};
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::object::{Dict, Stream};
use hayro::hayro_syntax::page::Page as PdfPage;
use hayro::kurbo::{BezPath, PathEl, Point, Rect, Shape};
use siphasher::sip128::{Hasher128, SipHasher13};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bbox {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Bbox {
    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }
    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }
    pub fn area(&self) -> f32 {
        self.width().max(0.0) * self.height().max(0.0)
    }
    pub fn cx(&self) -> f32 {
        (self.x0 + self.x1) / 2.0
    }
    pub fn cy(&self) -> f32 {
        (self.y0 + self.y1) / 2.0
    }
    pub fn union(&self, o: &Bbox) -> Bbox {
        Bbox { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
    /// Fracción de `o` cubierta por `self`.
    pub fn overlap(&self, o: &Bbox) -> f32 {
        let i = Bbox { x0: self.x0.max(o.x0), y0: self.y0.max(o.y0), x1: self.x1.min(o.x1), y1: self.y1.min(o.y1) };
        i.area() / o.area().max(0.01)
    }
    pub fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
}

#[derive(Debug, Clone)]
pub struct Word {
    pub text: String,
    pub bbox: Bbox,
    pub baseline: f32,
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub ocr: bool,
}

impl Word {
    /// Palabra reconocida por OCR: la caja incluye margen y no hay tipografía.
    pub fn scanned(text: String, b: Bbox) -> Word {
        let size = b.height() * 0.68;
        Word { text, baseline: b.cy() + size * 0.35, size, bbox: b, bold: false, italic: false, mono: false, ocr: true }
    }
}

/// Línea recta horizontal o vertical.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub horizontal: bool,
    /// Posición en el eje perpendicular.
    pub at: f32,
    pub from: f32,
    pub to: f32,
}

#[derive(Debug, Clone)]
pub struct Figure {
    pub bbox: Bbox,
    pub png: Option<Vec<u8>>,
}

#[derive(Debug, Default)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    pub words: Vec<Word>,
    pub rules: Vec<Rule>,
    pub images: Vec<Figure>,
    pub scanned: bool,
    /// Glifos sin equivalente Unicode.
    unmapped: usize,
    chars: usize,
    paths: usize,
}

impl Page {
    pub fn blank(width: f32, height: f32) -> Page {
        Page { width, height, ..Default::default() }
    }

    fn area(&self) -> f32 {
        (self.width * self.height).max(1.0)
    }

    /// Hace falta OCR si el texto digital falta, es ilegible, o la página es en
    /// realidad un escaneo con algún sello o firma digital encima.
    pub fn needs_ocr(&self) -> bool {
        let images: f32 = self.images.iter().map(|f| f.bbox.area()).sum::<f32>() / self.area();
        if self.unmapped * 3 > self.chars.max(1) && self.unmapped > 10 {
            return true;
        }
        if self.chars < 20 {
            return images > 0.05 || self.paths > 200;
        }
        self.images.iter().any(|f| {
            let inside: usize = self.words.iter().filter(|w| f.bbox.holds(w.bbox.cx(), w.bbox.cy())).map(|w| w.text.len()).sum();
            f.bbox.area() > self.area() * 0.5 && inside < 200
        })
    }

    /// El propio escaneo no es una figura del documento.
    pub fn drop_background_images(&mut self) {
        let area = self.area();
        let limit = if self.scanned { 0.5 } else { 0.85 };
        let has_text = !self.words.is_empty();
        let (w, h) = (self.width, self.height);
        self.images.retain(|f| {
            let b = f.bbox;
            b.width() > 16.0
                && b.height() > 16.0
                && b.area() > area * 0.003
                && !(has_text && b.area() > area * limit)
                && b.x0 < w
                && b.y0 < h
        });
        // Muchos PDF trocean una figura en tiras: se recomponen.
        let mut merged: Vec<Figure> = Vec::new();
        for f in self.images.drain(..) {
            let mut b = f.bbox;
            while let Some(i) = merged.iter().position(|m| {
                let grown = Bbox { x0: m.bbox.x0 - 2.0, y0: m.bbox.y0 - 2.0, x1: m.bbox.x1 + 2.0, y1: m.bbox.y1 + 2.0 };
                grown.overlap(&b) > 0.8
                    || b.overlap(&m.bbox) > 0.8
                    || ((m.bbox.x0 - b.x0).abs() < 2.0 && (m.bbox.x1 - b.x1).abs() < 2.0 && grown.overlap(&b) > 0.0)
            }) {
                b = b.union(&merged.swap_remove(i).bbox);
            }
            merged.push(Figure { bbox: b, png: None });
        }
        self.images = merged;
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Style {
    bold: bool,
    italic: bool,
    mono: bool,
}

impl Style {
    fn from_name(name: &str) -> Style {
        let n = name.to_lowercase();
        let has = |l: &[&str]| l.iter().any(|b| n.contains(b));
        Style {
            bold: has(&["bold", "black", "heavy", "-bd", "cmbx", "sfbx"]),
            italic: has(&["italic", "oblique", "cmti", "sfti"]),
            mono: has(&["mono", "courier", "consol", "cmtt", "sftt", "fixed"]),
        }
    }
}

/// Estilo de cada programa de fuente del documento.
///
/// hayro no da el nombre de las fuentes Type1 ni de las estándar, pero sí una
/// huella de su contenido: se calcula la misma a partir del PDF para asociarla
/// con el nombre. Si la huella no coincidiera, solo se perdería la negrita.
pub struct Fonts {
    styles: HashMap<u128, Style>,
    seen: HashSet<String>,
}

impl Fonts {
    pub fn new() -> Fonts {
        use StandardFont::*;
        let std = [
            (HelveticaBold, "bold"),
            (HelveticaOblique, "italic"),
            (HelveticaBoldOblique, "bolditalic"),
            (Courier, "mono"),
            (CourierBold, "monobold"),
            (CourierOblique, "monoitalic"),
            (CourierBoldOblique, "monobolditalic"),
            (TimesBold, "bold"),
            (TimesItalic, "italic"),
            (TimesBoldItalic, "bolditalic"),
        ];
        let styles = std.into_iter().map(|(f, n)| {
            let (data, index) = f.get_font_data();
            (fingerprint((*data).as_ref(), index), Style::from_name(n))
        });
        Fonts { styles: styles.collect(), seen: HashSet::new() }
    }

    fn scan(&mut self, fonts: &Dict<'_>, x_objects: &Dict<'_>, depth: usize) {
        for key in fonts.keys() {
            let Some(font) = fonts.get::<Dict<'_>>(&*key) else { continue };
            let Some(name) = font.get::<hayro::hayro_syntax::object::Name<'_>>("BaseFont") else { continue };
            let name = name.as_str().to_owned();
            let Some(desc) = font.get::<Dict<'_>>("FontDescriptor") else { continue };
            if !self.seen.insert(name.clone()) {
                continue;
            }
            let file = desc.get::<Stream<'_>>("FontFile3").or_else(|| desc.get::<Stream<'_>>("FontFile"));
            if let Some(data) = file.and_then(|f| f.decoded_data().ok().map(|d| d.into_owned())) {
                self.styles.insert(fingerprint(&data, 0), Style::from_name(&name));
            }
        }
        if depth < 4 {
            for key in x_objects.keys() {
                let Some(res) = x_objects.get::<Stream<'_>>(&*key).and_then(|x| x.dict().get::<Dict<'_>>("Resources")) else { continue };
                let sub = |n: &str| res.get::<Dict<'_>>(n).unwrap_or_default();
                self.scan(&sub("Font"), &sub("XObject"), depth + 1);
            }
        }
    }
}

fn fingerprint(data: &[u8], index: u32) -> u128 {
    let mut h = SipHasher13::new();
    (data, index).hash(&mut h);
    h.finish128().as_u128()
}

struct Char {
    text: String,
    x0: f32,
    x1: f32,
    y: f32,
    size: f32,
    /// Cuarto de vuelta de la línea base (0 = horizontal).
    turn: u8,
    style: Style,
}

struct Collector<'f> {
    chars: Vec<Char>,
    rules: Vec<Rule>,
    images: Vec<Bbox>,
    fonts: &'f mut Fonts,
    unmapped: usize,
    paths: usize,
    page: Rect,
}

pub fn page(pdf: &Pdf, page: &PdfPage<'_>, fonts: &mut Fonts) -> Page {
    fonts.scan(&page.resources().fonts, &page.resources().x_objects, 0);
    let (w, h) = page.render_dimensions();
    let cache = InterpreterCache::new();
    let rect = Rect::new(0.0, 0.0, w as f64, h as f64);
    let mut ctx = Context::new(page.initial_transform(true).to_kurbo(), rect, &cache, pdf.xref(), InterpreterSettings::default());
    let mut c = Collector { chars: Vec::new(), rules: Vec::new(), images: Vec::new(), fonts, unmapped: 0, paths: 0, page: rect };
    interpret_page(page, &mut ctx, &mut c);
    c.finish(w, h)
}

impl Collector<'_> {
    fn finish(mut self, w: f32, h: f32) -> Page {
        let count = self.chars.len();
        let turned = |t: u8| self.chars.iter().filter(|c| c.turn == t).count();
        let turn = (0..4).max_by_key(|t| turned(*t)).filter(|_| count > 0).unwrap_or(0);
        // El texto girado respecto al resto son sellos y notas al margen.
        self.chars.retain(|c| c.turn == turn);
        let mut page = Page {
            width: w,
            height: h,
            rules: self.rules,
            images: self.images.into_iter().map(|bbox| Figure { bbox, png: None }).collect(),
            unmapped: self.unmapped,
            chars: count,
            paths: self.paths,
            ..Default::default()
        };
        if turn % 2 == 1 {
            // Página apaisada sin marcar: las líneas de tabla no están giradas.
            page.rules.clear();
            page.images.clear();
            (page.width, page.height) = (h, w);
        }
        page.words = words(self.chars);
        let (w, h) = (page.width, page.height);
        // `turn` deja coordenadas negativas en los ejes invertidos.
        for wd in &mut page.words {
            let dx = if matches!(turn, 2 | 3) { w } else { 0.0 };
            let dy = if matches!(turn, 1 | 2) { h } else { 0.0 };
            wd.bbox = Bbox { x0: wd.bbox.x0 + dx, x1: wd.bbox.x1 + dx, y0: wd.bbox.y0 + dy, y1: wd.bbox.y1 + dy };
            wd.baseline += dy;
        }
        page
    }

    fn style(&mut self, g: &Glyph) -> Style {
        let Glyph::Outline(o) = g else { return Style::default() };
        *self.fonts.styles.entry(o.identifier().font_key()).or_insert_with(|| {
            let Some(f) = o.font_data() else { return Style::default() };
            let s = Style::from_name(&f.postscript_name.unwrap_or_default());
            Style { bold: s.bold || f.weight.is_some_and(|w| w >= 600), italic: s.italic || f.is_italic, mono: s.mono || f.is_monospace }
        })
    }

    fn line(&mut self, a: Point, b: Point) {
        let (dx, dy) = ((b.x - a.x).abs(), (b.y - a.y).abs());
        if dy < 1.0 && dx > 5.0 {
            self.rules.push(Rule { horizontal: true, at: ((a.y + b.y) / 2.0) as f32, from: a.x.min(b.x) as f32, to: a.x.max(b.x) as f32 });
        } else if dx < 1.0 && dy > 5.0 {
            self.rules.push(Rule { horizontal: false, at: ((a.x + b.x) / 2.0) as f32, from: a.y.min(b.y) as f32, to: a.y.max(b.y) as f32 });
        }
    }
}

impl Device<'_> for Collector<'_> {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        for g in run.glyphs() {
            let t = props.transform * g.transform();
            let o = t * Point::ZERO;
            let up = t * Point::new(0.0, 1000.0) - o;
            let right = t * Point::new(1000.0, 0.0) - o;
            let size = up.hypot();
            if size < 1.0 || !size.is_finite() || !self.page.contains(o) {
                continue;
            }
            let text = match g.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => {
                    self.unmapped += 1;
                    continue;
                }
            };
            if text.chars().any(|c| {
                c == '\u{FFFD}' || ('\u{E000}'..='\u{F8FF}').contains(&c) && !matches!(c, '\u{F0B7}' | '\u{F0A7}' | '\u{F0D8}' | '\u{F0FC}')
            }) {
                self.unmapped += 1;
                continue;
            }
            let style = self.style(g);
            let advance = match &**g {
                Glyph::Outline(g) => g.advance_width(),
                Glyph::Type3(g) => g.advance_width(),
            };
            let len = advance.filter(|a| a.is_finite()).unwrap_or(500.0) as f64 / 1000.0 * right.hypot();
            let turn = if right.x.abs() >= right.y.abs() {
                if right.x >= 0.0 { 0 } else { 2 }
            } else if right.y > 0.0 {
                1
            } else {
                3
            };
            // Coordenadas en el sistema de la propia línea de texto.
            let (x, y) = match turn {
                0 => (o.x, o.y),
                1 => (o.y, -o.x),
                2 => (-o.x, -o.y),
                _ => (-o.y, o.x),
            };
            self.chars.push(Char { text, x0: x as f32, x1: (x + len) as f32, y: y as f32, size: size as f32, turn, style });
        }
    }

    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'_>, mode: &DrawMode) {
        self.paths += 1;
        if let Paint::Color(c) = &props.paint {
            let [r, g, b, a] = c.to_rgba().to_rgba8();
            // Un relleno blanco es fondo, no una línea.
            if a < 10 || (matches!(mode, DrawMode::Fill(_)) && r > 250 && g > 250 && b > 250) {
                return;
            }
        }
        let path = props.transform * path.clone();
        if let DrawMode::Fill(_) = mode {
            let b = path.bounding_box();
            let mid = b.center();
            if b.height() < 3.0 {
                self.line(Point::new(b.x0, mid.y), Point::new(b.x1, mid.y));
            } else if b.width() < 3.0 {
                self.line(Point::new(mid.x, b.y0), Point::new(mid.x, b.y1));
            } else if path.elements().len() <= 7 && path.elements().iter().all(|e| !matches!(e, PathEl::QuadTo(..) | PathEl::CurveTo(..))) {
                // Fondo de celda: sus bordes delimitan igual que una línea.
                for (a, z) in
                    [((b.x0, b.y0), (b.x1, b.y0)), ((b.x0, b.y1), (b.x1, b.y1)), ((b.x0, b.y0), (b.x0, b.y1)), ((b.x1, b.y0), (b.x1, b.y1))]
                {
                    self.line(a.into(), z.into());
                }
            }
            return;
        }
        for s in path.segments() {
            if let hayro::kurbo::PathSeg::Line(l) = s {
                self.line(l.p0, l.p1);
            }
        }
    }

    fn draw_image(&mut self, image: Image<'_, '_>, props: ImageDrawProps<'_>) {
        let r = Rect::new(0.0, 0.0, image.width() as f64, image.height() as f64);
        let mut b = props.transform.transform_rect_bbox(r);
        b = b.intersect(self.page);
        if b.width() > 0.0 && b.height() > 0.0 {
            self.images.push(Bbox { x0: b.x0 as f32, y0: b.y0 as f32, x1: b.x1 as f32, y1: b.y1 as f32 });
        }
    }

    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode, _: bool, _: bool) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Agrupa caracteres en palabras por posición, no por orden de dibujo.
fn words(mut chars: Vec<Char>) -> Vec<Word> {
    // Primero filas (líneas base cercanas) y, dentro, de izquierda a derecha.
    chars.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<(f32, Vec<Char>)> = Vec::new();
    for c in chars {
        match rows.last_mut() {
            Some((y, r)) if (c.y - *y).abs() < 0.22 * c.size.min(r[0].size).max(4.0) => r.push(c),
            _ => rows.push((c.y, vec![c])),
        }
    }
    let mut out: Vec<Word> = Vec::new();
    for (_, mut row) in rows {
        row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut cur: Option<Word> = None;
        let mut last: Option<(String, f32, f32)> = None;
        for c in row {
            if c.text.trim().is_empty() {
                out.extend(cur.take());
                continue;
            }
            // Negrita simulada dibujando dos veces la misma letra.
            if last.as_ref().is_some_and(|(t, x, s)| *t == c.text && (c.x0 - x).abs() < 0.12 * c.size && (s - c.size).abs() < 0.5) {
                if let Some(w) = &mut cur {
                    w.bold = true;
                }
                continue;
            }
            last = Some((c.text.clone(), c.x0, c.size));
            let joins = cur.as_ref().is_some_and(|w| {
                let gap = c.x0 - w.bbox.x1;
                gap < 0.17 * c.size.min(w.size)
                    && gap > -0.6 * c.size
                    && (w.size - c.size).abs() < 0.25 * w.size
                    && w.bold == c.style.bold
                    && w.mono == c.style.mono
                    && w.italic == c.style.italic
            });
            let b = Bbox { x0: c.x0, x1: c.x1.max(c.x0 + 0.1), y0: c.y - 0.78 * c.size, y1: c.y + 0.22 * c.size };
            match &mut cur {
                Some(w) if joins => {
                    w.text.push_str(&c.text);
                    w.bbox = w.bbox.union(&b);
                }
                _ => {
                    out.extend(cur.replace(Word {
                        text: c.text,
                        bbox: b,
                        baseline: c.y,
                        size: c.size,
                        bold: c.style.bold,
                        italic: c.style.italic,
                        mono: c.style.mono,
                        ocr: false,
                    }));
                }
            }
        }
        out.extend(cur);
    }
    for w in &mut out {
        w.text = clean(&w.text);
    }
    out.retain(|w| !w.text.is_empty());
    out
}

fn clean(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            '\u{F0B7}' | '\u{F0A7}' | '\u{F0D8}' | '\u{F0FC}' => out.push('•'),
            '\u{00A0}' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.trim().to_owned()
}
