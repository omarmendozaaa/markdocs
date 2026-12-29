//! De palabras con posición a bloques: columnas, párrafos, títulos, listas,
//! código y encabezados repetidos.

use super::extract::{Bbox, Figure, Page, Word};
use super::table;
use crate::doc::{Block, Doc, Fmt, Run, esc, inline};
use std::collections::HashMap;

/// Tramo de línea: palabras contiguas sobre la misma línea base.
#[derive(Debug, Clone)]
pub struct Seg {
    pub words: Vec<Word>,
    pub bbox: Bbox,
    pub baseline: f32,
    pub size: f32,
}

impl Seg {
    pub fn text(&self) -> String {
        join_words(self.words.iter().collect())
    }

    fn plain(&self) -> String {
        let mut s = String::new();
        for (i, w) in self.words.iter().enumerate() {
            if i > 0 && spaced(&self.words[i - 1], w) {
                s.push(' ');
            }
            s.push_str(&w.text);
        }
        s
    }

    /// Tamaño y línea base los da la mayoría: ni viñetas ni superíndices.
    fn measure(&mut self) {
        let same = |a: &Word| self.words.iter().filter(|w| (w.size - a.size).abs() < 0.5).map(|w| w.text.len()).sum::<usize>();
        if let Some((size, base)) = self.words.iter().max_by_key(|w| same(w)).map(|w| (w.size, w.baseline)) {
            (self.size, self.baseline) = (size, base);
        }
    }

    fn all(&self, f: impl Fn(&Word) -> bool) -> bool {
        self.words.iter().filter(|w| w.text.chars().any(char::is_alphanumeric)).all(f)
            && self.words.iter().any(|w| w.text.chars().any(char::is_alphanumeric))
    }

    /// Diagrama hecho con caracteres de cuadro: pierde el sentido sin alinear.
    fn drawn(&self) -> bool {
        self.words.iter().flat_map(|w| w.text.chars()).any(|c| ('\u{2500}'..='\u{257F}').contains(&c))
    }

    fn ocr(&self) -> bool {
        self.words[0].ocr
    }
}

/// Entre dos palabras vecinas va espacio salvo que estén pegadas (cambio de
/// formato a mitad de palabra, superíndices).
fn spaced(a: &Word, b: &Word) -> bool {
    a.ocr || b.ocr || b.bbox.x0 - a.bbox.x1 > 0.12 * a.size.min(b.size) || b.bbox.x0 < a.bbox.x0
}

/// Texto de una celda: palabras en orden de lectura, ya escapadas.
pub fn join_words(mut words: Vec<&Word>) -> String {
    words.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
    let mut lines: Vec<Vec<&Word>> = Vec::new();
    for w in words {
        match lines.last_mut() {
            Some(l) if (w.baseline - l[0].baseline).abs() < 0.5 * w.size.max(l[0].size) => l.push(w),
            _ => lines.push(vec![w]),
        }
    }
    let mut out = String::new();
    for l in &mut lines {
        l.sort_by(|a, b| a.bbox.x0.total_cmp(&b.bbox.x0));
        let mut line = String::new();
        for (i, w) in l.iter().enumerate() {
            if i > 0 && spaced(l[i - 1], w) {
                line.push(' ');
            }
            line.push_str(&w.text);
        }
        append_line(&mut out, &line);
    }
    esc(&out)
}

/// Añade una línea deshaciendo la partición silábica.
fn append_line(out: &mut String, line: &str) {
    if hyphenated(out) && line.starts_with(char::is_lowercase) {
        out.pop();
    } else if !out.is_empty() {
        out.push(' ');
    }
    out.push_str(line);
}

fn hyphenated(t: &str) -> bool {
    let mut c = t.chars().rev();
    matches!(c.next(), Some('-' | '\u{2010}' | '\u{AD}')) && c.next().is_some_and(char::is_alphabetic)
}

enum Item {
    Line(Seg),
    Table(Vec<Vec<String>>),
    Figure(Vec<u8>),
}

struct Placed {
    item: Item,
    bbox: Bbox,
    /// Límites horizontales de la columna donde está.
    column: (f32, f32),
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Text,
    Bullet,
    Number(u32),
    Code,
}

struct Para {
    kind: Kind,
    lines: Vec<Seg>,
    column: (f32, f32),
    page: usize,
}

enum Piece {
    Para(Para),
    Table(Vec<Vec<String>>),
    Figure(Option<Vec<u8>>),
}

pub fn build(doc: &mut Doc, mut pages: Vec<Page>, tables: bool) {
    dedupe_figures(&mut pages);
    // Un documento escrito entero a máquina no es código.
    let (mono, all) =
        pages.iter().flat_map(|p| &p.words).fold((0, 0), |(m, n), w| (m + if w.mono { w.text.len() } else { 0 }, n + w.text.len()));
    if mono * 10 > all * 6 {
        pages.iter_mut().flat_map(|p| &mut p.words).for_each(|w| w.mono = false);
    }
    let mut found: Vec<Vec<table::Found>> = Vec::new();
    let mut segs: Vec<Vec<Seg>> = Vec::new();
    for p in &mut pages {
        let mut words = std::mem::take(&mut p.words);
        // El texto que forma parte de una figura ya se ve en ella.
        words.retain(|w| !p.images.iter().any(|f| f.png.is_some() && f.bbox.overlap(&w.bbox) > 0.9));
        found.push(if tables { table::ruled(&p.rules, &mut words) } else { Vec::new() });
        segs.push(segments(words));
    }
    drop_running_heads(&pages, &mut segs);
    let mut pieces: Vec<Piece> = Vec::new();
    for (n, (page, mut segs)) in pages.into_iter().zip(segs).enumerate() {
        let mut tabs = std::mem::take(&mut found[n]);
        if tables {
            segs = aligned_tables(segs, &mut tabs, 0);
        }
        let mut items: Vec<Placed> = Vec::new();
        let full = (0.0, page.width);
        items.extend(segs.into_iter().map(|s| Placed { bbox: s.bbox, item: Item::Line(s), column: full }));
        items.extend(tabs.into_iter().map(|t| Placed { bbox: t.bbox, item: Item::Table(t.rows), column: full }));
        items.extend(page.images.into_iter().map(|f| Placed { bbox: f.bbox, item: Item::Figure(f.png.unwrap_or_default()), column: full }));
        let mut ordered = Vec::with_capacity(items.len());
        order(items, 0, &mut ordered);
        paragraphs(ordered, n, &mut pieces);
    }
    emit(doc, join_across_pages(pieces));
}

/// Busca tablas sin líneas dentro de cada columna de texto: dos columnas de
/// prosa enfrentadas parecen una tabla si se miran juntas.
fn aligned_tables(segs: Vec<Seg>, out: &mut Vec<table::Found>, depth: usize) -> Vec<Seg> {
    let mut segs = segs;
    let cut = gutter(&segs.iter().map(|s| &s.bbox).collect::<Vec<_>>());
    let Some(cut) = cut.filter(|_| depth < 5) else {
        out.extend(table::aligned(&mut segs));
        return segs;
    };
    let (wide, rest): (Vec<_>, Vec<_>) = segs.into_iter().partition(|s| s.bbox.x0 < cut && s.bbox.x1 > cut);
    let (left, right): (Vec<_>, Vec<_>) = rest.into_iter().partition(|s| s.bbox.x1 <= cut);
    let mut free = wide;
    free.extend(aligned_tables(left, out, depth + 1));
    free.extend(aligned_tables(right, out, depth + 1));
    free
}

/// Un logotipo repetido en cada página se conserva solo la primera vez.
fn dedupe_figures(pages: &mut [Page]) {
    let key = |f: &Figure| [f.bbox.x0, f.bbox.y0, f.bbox.x1, f.bbox.y1].map(|v| (v / 4.0).round() as i32);
    let mut count: HashMap<[i32; 4], usize> = HashMap::new();
    for f in pages.iter().flat_map(|p| &p.images) {
        *count.entry(key(f)).or_default() += 1;
    }
    let mut seen = std::collections::HashSet::new();
    for p in pages.iter_mut() {
        let small = p.width * p.height * 0.08;
        p.images.retain(|f| count[&key(f)] < 3 || f.bbox.area() > small || seen.insert(key(f)));
    }
}

fn segments(mut words: Vec<Word>) -> Vec<Seg> {
    words.sort_by(|a, b| a.bbox.x0.total_cmp(&b.bbox.x0));
    let mut segs: Vec<Seg> = Vec::new();
    for w in words {
        let best = segs
            .iter_mut()
            .filter_map(|s| {
                let last = s.words.last()?;
                let gap = w.bbox.x0 - last.bbox.x1;
                let dy = (w.baseline - s.baseline).abs();
                let small = w.size < 0.8 * s.size || s.size < 0.8 * w.size;
                let near = dy < if small { 0.55 } else { 0.3 } * w.size.max(s.size);
                // Tras una viñeta suele haber un tabulador.
                let is_marker = s.words.len() == 1 && marker(&format!("{} x", last.text)).is_some();
                let limit = if is_marker {
                    4.5
                } else if small {
                    0.4
                } else {
                    1.1
                } * w.size.max(s.size);
                (near && gap > -0.5 * w.size && gap < limit).then_some((dy + gap.max(0.0) * 0.1, s))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            Some((_, s)) => {
                s.bbox = s.bbox.union(&w.bbox);
                s.words.push(w);
                s.measure();
            }
            None => segs.push(Seg { bbox: w.bbox, baseline: w.baseline, size: w.size, words: vec![w] }),
        }
    }
    segs
}

/// Quita encabezados, pies y números de página.
fn drop_running_heads(pages: &[Page], segs: &mut [Vec<Seg>]) {
    if pages.len() < 2 {
        return;
    }
    let edge = |s: &Seg, h: f32| s.bbox.y1 < h * 0.09 || s.bbox.y0 > h * 0.91;
    let key = |s: &Seg| {
        s.plain()
            .chars()
            .map(|c| if c.is_ascii_digit() { '#' } else { c })
            .collect::<String>()
            .replace("##", "#")
            .replace("##", "#")
            .to_lowercase()
    };
    let mut count: HashMap<String, usize> = HashMap::new();
    for (p, ss) in pages.iter().zip(segs.iter()) {
        let keys: std::collections::HashSet<String> = ss.iter().filter(|s| edge(s, p.height)).map(key).collect();
        for k in keys {
            *count.entry(k).or_default() += 1;
        }
    }
    let n = pages.len();
    for (p, ss) in pages.iter().zip(segs.iter_mut()) {
        ss.retain(|s| {
            if !edge(s, p.height) {
                return true;
            }
            let k = key(s);
            let c = count.get(&k).copied().unwrap_or(0);
            let bare: String = k.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '–' | '—' | '.' | '|' | '/')).collect();
            let number =
                ["#", "página#", "pág#", "page#", "p#", "#de#", "#of#", "##", "página#de#", "pág#de#", "page#of#"].contains(&bare.as_str());
            !(number || (n >= 3 && c >= 3.max(n * 2 / 5)) || (n == 2 && c == 2))
        });
    }
}

/// Orden de lectura: detecta columnas y lee cada banda de izquierda a derecha.
fn order(items: Vec<Placed>, depth: usize, out: &mut Vec<Placed>) {
    if depth < 5
        && let Some(cut) = gutter(&items.iter().filter(|i| matches!(i.item, Item::Line(_))).map(|i| &i.bbox).collect::<Vec<_>>())
    {
        // Lo que cruza el medianil (títulos, figuras anchas) separa bandas.
        let (mut wide, rest): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| i.bbox.x0 < cut && i.bbox.x1 > cut);
        wide.sort_by(|a, b| a.bbox.y0.total_cmp(&b.bbox.y0));
        let mut rest = rest;
        for w in wide.into_iter().map(Some).chain([None]) {
            let limit = w.as_ref().map_or(f32::MAX, |w| w.bbox.cy());
            let (band, after): (Vec<_>, Vec<_>) = rest.into_iter().partition(|i| i.bbox.cy() < limit);
            rest = after;
            let (left, right): (Vec<_>, Vec<_>) = band.into_iter().partition(|i| i.bbox.x1 <= cut);
            order(left, depth + 1, out);
            order(right, depth + 1, out);
            out.extend(w);
        }
        return;
    }
    let mut items = items;
    let start = out.len();
    // Filas por línea base; dentro de cada una, de izquierda a derecha.
    let y = |p: &Placed| match &p.item {
        Item::Line(s) => s.baseline,
        _ => p.bbox.y0,
    };
    items.sort_by(|a, b| y(a).total_cmp(&y(b)));
    let mut row: Vec<Placed> = Vec::new();
    for i in items {
        if let Some(first) = row.first()
            && (y(&i) - y(first)).abs() > 3.0
        {
            row.sort_by(|a, b| a.bbox.x0.total_cmp(&b.bbox.x0));
            out.append(&mut row);
        }
        row.push(i);
    }
    row.sort_by(|a, b| a.bbox.x0.total_cmp(&b.bbox.x0));
    out.append(&mut row);
    // El ancho de la columna se mide con las líneas vecinas: una página puede
    // tener bloques de anchos distintos.
    let boxes: Vec<Option<Bbox>> = out[start..].iter().map(|p| matches!(p.item, Item::Line(_)).then_some(p.bbox)).collect();
    for (i, p) in out[start..].iter_mut().enumerate() {
        let reach = |r: std::ops::Range<usize>| {
            let near = boxes[r].iter().flatten().filter(|b| b.x0 < p.bbox.x1 && b.x1 > p.bbox.x0);
            near.fold((p.bbox.x0, p.bbox.x1), |m, b| (m.0.min(b.x0), m.1.max(b.x1)))
        };
        let (before, after) = (reach(i.saturating_sub(5)..i), reach(i..(i + 6).min(boxes.len())));
        // Al cambiar de ancho manda el lado más estrecho.
        p.column = (before.0.min(after.0), if i < 1 { after.1 } else { before.1.min(after.1) });
    }
}

/// Busca un medianil vertical con texto corrido a ambos lados.
fn gutter(lines: &[&Bbox]) -> Option<f32> {
    if lines.len() < 8 {
        return None;
    }
    let mut best: Option<(i64, f32)> = None;
    let mut ends: Vec<f32> = lines.iter().map(|b| b.x1).collect();
    ends.sort_by(f32::total_cmp);
    ends.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    for x in ends {
        let cut = x + 3.0;
        let left: Vec<&&Bbox> = lines.iter().filter(|b| b.x1 <= cut).collect();
        let right: Vec<&&Bbox> = lines.iter().filter(|b| b.x0 >= cut).collect();
        let cross = lines.len() - left.len() - right.len();
        let least = left.len().min(right.len());
        if least < 4 || cross * 3 > lines.len() {
            continue;
        }
        let span = |v: &[&&Bbox]| {
            let b = v.iter().skip(1).fold(**v[0], |m, b| m.union(b));
            let mut w: Vec<f32> = v.iter().map(|b| b.width()).collect();
            w.sort_by(f32::total_cmp);
            (b, w[w.len() / 2])
        };
        let ((lb, lw), (rb, rw)) = (span(&left), span(&right));
        let shared = lb.y1.min(rb.y1) - lb.y0.max(rb.y0);
        // Una columna con muchos trozos cortos (fórmulas, diagramas) sigue
        // siendo prosa si bastantes líneas la llenan; las de una tabla no.
        let full = |v: &[&&Bbox], side: &Bbox| {
            let n = v.iter().filter(|b| b.width() > 0.75 * side.width()).count();
            side.width() > 150.0 && n >= 6 && n * 7 >= v.len()
        };
        let prose = lw > 0.5 * lb.width() && rw > 0.5 * rb.width() && lw.min(rw) > 60.0
            || cross * 10 < lines.len() && full(&left, &lb) && full(&right, &rb);
        if shared < 0.4 * lb.height().min(rb.height()) || !prose {
            continue;
        }
        let score = least as i64 * 2 - cross as i64 * 3;
        if best.is_none_or(|(s, _)| score > s) {
            // El corte va en medio del hueco.
            let next = right.iter().map(|b| b.x0).fold(f32::MAX, f32::min);
            best = Some((score, (cut + next.max(cut)) / 2.0));
        }
    }
    best.map(|b| b.1)
}

/// Reconoce el principio de un elemento de lista: (tipo, longitud en bytes).
pub fn marker(t: &str) -> Option<(MarkerKind, usize)> {
    let (first, _) = t.split_once(' ')?;
    if first.chars().count() == 1 && "•◦▪▫‣●○■□◆➢➤✓✔–—-*·o".contains(first) {
        return Some((MarkerKind::Bullet, first.len() + 1));
    }
    let body = first.strip_prefix('(').unwrap_or(first);
    let num = body.strip_suffix(['.', ')'])?;
    if !num.is_empty() && num.len() <= 3 && num.bytes().all(|b| b.is_ascii_digit()) {
        return Some((MarkerKind::Number(num.parse().ok()?), first.len() + 1));
    }
    if body.ends_with(')')
        && num.len() <= 4
        && (num.len() == 1 && num.bytes().all(|b| b.is_ascii_lowercase()) || !num.is_empty() && num.bytes().all(|b| b"ivx".contains(&b)))
    {
        return Some((MarkerKind::Label, 0));
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MarkerKind {
    Bullet,
    Number(u32),
    /// `a)`, `iv)`: Markdown no lo tiene; se conserva la etiqueta en el texto.
    Label,
}

fn paragraphs(items: Vec<Placed>, page: usize, out: &mut Vec<Piece>) {
    let leading = {
        let lines: Vec<&Seg> = items.iter().filter_map(|i| if let Item::Line(s) = &i.item { Some(s) } else { None }).collect();
        let mut d: Vec<f32> = lines
            .windows(2)
            .filter(|w| (w[0].size - w[1].size).abs() < 0.1 * w[0].size)
            .map(|w| (w[1].baseline - w[0].baseline) / w[1].size)
            .filter(|d| (0.9..2.6).contains(d))
            .collect();
        d.sort_by(f32::total_cmp);
        // El interlineado interno es menor que el salto entre párrafos.
        d.get(d.len() / 3).copied().unwrap_or(1.3)
    };
    let mut cur: Option<Para> = None;
    for p in items {
        let seg = match p.item {
            Item::Line(s) => s,
            Item::Table(rows) => {
                out.extend(cur.take().map(Piece::Para));
                out.push(Piece::Table(rows));
                continue;
            }
            Item::Figure(png) => {
                out.extend(cur.take().map(Piece::Para));
                out.push(Piece::Figure((!png.is_empty()).then_some(png)));
                continue;
            }
        };
        let kind = if seg.all(|w| w.mono) || seg.drawn() {
            Kind::Code
        } else {
            match marker(&seg.plain()).map(|m| m.0) {
                Some(MarkerKind::Number(n)) => Kind::Number(n),
                Some(_) => Kind::Bullet,
                None => Kind::Text,
            }
        };
        if let Some(c) = &mut cur {
            let last = c.lines.last_mut().unwrap();
            let same_row = (seg.baseline - last.baseline).abs() < 0.4 * seg.size.max(last.size) && seg.bbox.x0 > last.bbox.x0;
            if same_row {
                last.bbox = last.bbox.union(&seg.bbox);
                last.words.extend(seg.words);
                continue;
            }
            if continues(c, &seg, &kind, p.column, leading) {
                c.lines.push(seg);
                continue;
            }
        }
        out.extend(cur.replace(Para { kind, lines: vec![seg], column: p.column, page }).map(Piece::Para));
    }
    out.extend(cur.map(Piece::Para));
}

fn continues(c: &Para, seg: &Seg, kind: &Kind, column: (f32, f32), leading: f32) -> bool {
    let last = c.lines.last().unwrap();
    let delta = seg.baseline - last.baseline;
    if c.kind == Kind::Code || *kind == Kind::Code {
        return c.kind == *kind && delta > 0.0 && delta < 3.0 * seg.size;
    }
    if *kind != Kind::Text {
        return false;
    }
    let tolerance = if seg.ocr() { 0.3 } else { 0.12 };
    if (seg.size - last.size).abs() > tolerance * last.size || (!seg.ocr() && seg.all(|w| w.bold) != last.all(|w| w.bold)) {
        return false;
    }
    let ended = ends_sentence(&last.plain());
    if delta <= 0.0 {
        // Salto a la columna siguiente.
        return !ended && seg.plain().starts_with(char::is_lowercase);
    }
    if delta > (leading * if seg.ocr() { 1.45 } else { 1.28 }).max(1.15) * seg.size {
        return false;
    }
    // Si la primera palabra cabía en la línea anterior, el salto es deliberado.
    let first = &seg.words[0].bbox;
    let slack = if seg.ocr() { 1.5 } else { 0.6 } * seg.size;
    if last.bbox.x1 + first.width() + 0.3 * seg.size < column.1 - slack && !hyphenated(&last.plain()) {
        return false;
    }
    // Sangría de primera línea.
    let indent = seg.bbox.x0 - last.bbox.x0;
    !(c.kind == Kind::Text && indent > 0.9 * seg.size && ended)
}

fn ends_sentence(t: &str) -> bool {
    t.trim_end_matches(['"', '”', '»', ')', '’']).ends_with(['.', ':', '!', '?', ';', '…'])
}

fn join_across_pages(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    for p in pieces {
        if let (Piece::Para(b), Some(Piece::Para(a))) = (&p, out.last_mut()) {
            let (la, lb) = (a.lines.last().unwrap(), &b.lines[0]);
            let same = (la.size - lb.size).abs() < 0.12 * la.size && la.all(|w| w.bold) == lb.all(|w| w.bold);
            if b.page == a.page + 1
                && b.kind == Kind::Text
                && a.kind != Kind::Code
                && same
                && !ends_sentence(&la.plain())
                && lb.plain().starts_with(char::is_lowercase)
            {
                let Piece::Para(b) = p else { unreachable!() };
                a.lines.extend(b.lines);
                a.page = b.page;
                continue;
            }
        }
        out.push(p);
    }
    out
}

/// Tamaño del texto normal: el que más caracteres acumula.
fn body_size<'a>(paras: impl Iterator<Item = &'a Para>) -> f32 {
    let mut weight: HashMap<i32, usize> = HashMap::new();
    for l in paras.flat_map(|p| &p.lines) {
        *weight.entry((l.size * 2.0).round() as i32).or_default() += l.plain().len();
    }
    // Se suman los vecinos: el OCR reparte el mismo cuerpo en varios valores.
    let near = |k: i32| (k - 1..=k + 1).filter_map(|i| weight.get(&i)).sum::<usize>();
    weight.keys().copied().max_by_key(|k| (near(*k), *k)).map_or(10.0, |k| k as f32 / 2.0)
}

fn emit(doc: &mut Doc, pieces: Vec<Piece>) {
    let paras = || pieces.iter().filter_map(|p| if let Piece::Para(p) = p { Some(p) } else { None });
    let digital = body_size(paras().filter(|p| !p.lines[0].ocr()));
    let scanned = body_size(paras().filter(|p| p.lines[0].ocr()));
    let ratio = |p: &Para| {
        let mut s: Vec<f32> = p.lines.iter().map(|l| l.size).collect();
        s.sort_by(f32::total_cmp);
        s[s.len() / 2] / if p.lines[0].ocr() { scanned } else { digital }
    };
    let titled = |p: &Para| {
        let t: String = p.lines.iter().map(Seg::plain).collect::<Vec<_>>().join(" ");
        p.kind != Kind::Code
            && p.kind != Kind::Bullet
            && p.lines.len() <= 4
            && t.chars().count() <= 200
            && t.chars().filter(|c| c.is_alphabetic()).count() >= 2
    };
    let big = |p: &Para| titled(p) && ratio(p) >= if p.lines[0].ocr() { 1.3 } else { 1.13 };
    // Cada tamaño distinto de título es un nivel.
    let mut sizes: Vec<f32> = paras().filter(|p| big(p)).map(ratio).collect();
    sizes.sort_by(|a, b| b.total_cmp(a));
    let mut levels: Vec<f32> = Vec::new();
    for s in sizes {
        if levels.last().is_none_or(|l| s < l * if scanned != 10.0 && digital == 10.0 { 0.85 } else { 0.94 }) {
            levels.push(s);
        }
    }
    let strong = |p: &Para| {
        let t = p.lines.last().unwrap().plain();
        titled(p)
            && !p.lines[0].ocr()
            && p.lines.len() <= 2
            && ratio(p) >= 0.95
            && p.lines.iter().all(|l| l.all(|w| w.bold))
            && !t.ends_with(['.', ',', ';', ':'])
            && p.lines.iter().map(|l| l.words.len()).sum::<usize>() <= 14
    };
    let mut heads: Vec<Option<u8>> = Vec::with_capacity(pieces.len());
    for p in &pieces {
        heads.push(match p {
            Piece::Para(p) if big(p) => levels.iter().rposition(|l| ratio(p) <= *l + 0.001).map(|i| (i as u8 + 1).min(5)),
            Piece::Para(p) if strong(p) => Some((levels.len() as u8 + 1).clamp(2, 6)),
            _ => None,
        });
    }
    // Márgenes izquierdos de la lista en curso, para deducir la anidación.
    let mut indents: Vec<f32> = Vec::new();
    for (p, head) in pieces.into_iter().zip(heads) {
        let p = match p {
            Piece::Para(p) => p,
            Piece::Table(rows) => {
                indents.clear();
                // Una tabla partida entre páginas repite o continúa columnas.
                doc.push(Block::Table(rows));
                continue;
            }
            Piece::Figure(png) => {
                indents.clear();
                let m = doc.image(png.unwrap_or_default(), "");
                doc.para(m);
                continue;
            }
        };
        if let Some(l) = head {
            indents.clear();
            let mut t = String::new();
            p.lines.iter().for_each(|s| append_line(&mut t, &s.plain()));
            doc.push(Block::Heading(l, esc(&t)));
            continue;
        }
        if p.kind == Kind::Code {
            indents.clear();
            doc.push(Block::Code(code(&p.lines)));
            continue;
        }
        let first = p.lines[0].plain();
        let skip = marker(&first).map_or(0, |m| m.1);
        let text = styled(&p.lines, if p.kind == Kind::Text { 0 } else { skip });
        if p.kind == Kind::Text {
            indents.clear();
            doc.para(text);
            continue;
        }
        let x = p.lines[0].bbox.x0 - p.column.0;
        let slack = 0.6 * p.lines[0].size;
        while indents.last().is_some_and(|i| *i > x + slack) {
            indents.pop();
        }
        if indents.last().is_none_or(|i| x > *i + slack) {
            indents.push(x);
        }
        let number = if let Kind::Number(n) = p.kind { Some(n) } else { None };
        doc.push(Block::Item { level: indents.len() - 1, number, text });
    }
}

fn code(lines: &[Seg]) -> String {
    let left = lines.iter().map(|l| l.bbox.x0).fold(f32::MAX, f32::min);
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        if i > 0 {
            let skipped = ((l.baseline - lines[i - 1].baseline) / (1.7 * l.size)) as usize;
            out.push_str(&"\n".repeat(1 + skipped.min(2)));
        }
        // La letra monoespaciada mide 0,6 em: los huecos se cuentan en espacios.
        let cell = 0.6 * l.size;
        let mut x = left;
        for w in &l.words {
            out.push_str(&" ".repeat(((w.bbox.x0 - x) / cell).round().max(0.0) as usize));
            out.push_str(&w.text);
            x = w.bbox.x1;
        }
    }
    out
}

/// Une las líneas de un párrafo conservando negrita y cursiva.
fn styled(lines: &[Seg], skip: usize) -> String {
    let mut runs: Vec<Run> = Vec::new();
    let mut skip = skip;
    for (li, l) in lines.iter().enumerate() {
        for (i, w) in l.words.iter().enumerate() {
            let mut t = w.text.as_str();
            if skip > 0 {
                // El marcador de lista: la palabra y su espacio.
                let n = t.len().min(skip);
                skip = skip.saturating_sub(n + 1);
                t = &t[n..];
                if t.is_empty() {
                    continue;
                }
            }
            let mut space = if i == 0 { li > 0 } else { spaced(&l.words[i - 1], w) };
            if i == 0
                && li > 0
                && t.starts_with(char::is_lowercase)
                && let Some(prev) = runs.last_mut().filter(|r| hyphenated(&r.text))
            {
                prev.text.pop();
                space = false;
            }
            if space && !runs.is_empty() {
                runs.push(Run { text: " ".into(), fmt: Fmt::default() });
            }
            let fmt = Fmt { bold: w.bold, italic: w.italic, code: w.mono, ..Default::default() };
            runs.push(Run { text: t.into(), fmt });
        }
    }
    inline(&runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x0: f32, row: usize, width: f32) -> Bbox {
        let y0 = 100.0 + row as f32 * 12.0;
        Bbox { x0, y0, x1: x0 + width, y1: y0 + 10.0 }
    }

    #[test]
    fn columns_with_diagrams_are_still_columns() {
        // Cada columna: ocho líneas llenas y veinte trozos cortos.
        let column = |x: f32| {
            let full = (0..8).map(move |r| line(x, r, 260.0));
            full.chain((8..18).flat_map(move |r| [line(x, r, 40.0), line(x + 60.0, r, 50.0)]))
        };
        let lines: Vec<Bbox> = column(30.0).chain(column(320.0)).collect();
        let cut = gutter(&lines.iter().collect::<Vec<_>>()).expect("hay dos columnas");
        assert!((290.0..320.0).contains(&cut), "{cut}");
    }

    #[test]
    fn a_table_is_not_two_columns() {
        let lines: Vec<Bbox> =
            (0..20).flat_map(|r| [line(30.0, r, 60.0), line(200.0, r, 40.0), line(330.0, r, 50.0), line(500.0, r, 45.0)]).collect();
        assert_eq!(gutter(&lines.iter().collect::<Vec<_>>()), None);
    }
}
