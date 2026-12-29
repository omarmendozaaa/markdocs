//! Modelo intermedio de documento y su serialización a Markdown.
//!
//! Cada lector produce un [`Doc`]; el texto de los bloques ya es Markdown en
//! línea. Las imágenes se representan con una marca privada dentro del texto,
//! así pueden aparecer en párrafos, listas o celdas, y se resuelven al escribir
//! según el [`ImageMode`] elegido.

use crate::{Error, ImageMode};
use base64::Engine as _;
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use std::path::Path;

const MARK_OPEN: char = '\u{F8F0}';
const MARK_CLOSE: char = '\u{F8F1}';
const PLACEHOLDER: &str = "<!-- image -->";
const URL_UNSAFE: &AsciiSet = &CONTROLS.add(b' ').add(b'(').add(b')').add(b'<').add(b'>').add(b'%').add(b'#').add(b'?');

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading(u8, String),
    Paragraph(String),
    Item {
        level: usize,
        number: Option<u32>,
        text: String,
    },
    Table(Vec<Vec<String>>),
    Code(String),
    Quote(String),
    Rule,
    /// Markdown que se copia sin tocar.
    Raw(String),
}

#[derive(Debug, Clone)]
enum Image {
    Data {
        bytes: Vec<u8>,
        ext: &'static str,
        alt: String,
    },
    Remote {
        url: String,
        alt: String,
    },
    /// Formato que no se puede mostrar en Markdown (EMF, WMF…).
    Unsupported,
}

#[derive(Debug, Default)]
pub struct Doc {
    pub blocks: Vec<Block>,
    pub pages: usize,
    images: Vec<Image>,
}

impl Doc {
    pub fn with_pages(pages: usize) -> Self {
        Doc { pages, ..Default::default() }
    }

    pub fn push(&mut self, b: Block) {
        let empty = match &b {
            Block::Heading(_, t) | Block::Paragraph(t) | Block::Quote(t) | Block::Raw(t) | Block::Code(t) => t.trim().is_empty(),
            Block::Item { text, .. } => text.trim().is_empty(),
            Block::Table(rows) => rows.iter().all(|r| r.iter().all(|c| c.trim().is_empty())),
            Block::Rule => false,
        };
        if !empty {
            self.blocks.push(b);
        }
    }

    pub fn para(&mut self, text: impl Into<String>) {
        self.push(Block::Paragraph(text.into()));
    }

    pub fn tables(&self) -> usize {
        self.blocks.iter().filter(|b| matches!(b, Block::Table(_))).count()
    }

    fn mark(&mut self, img: Image) -> String {
        self.images.push(img);
        format!("{MARK_OPEN}{}{MARK_CLOSE}", self.images.len() - 1)
    }

    /// Registra una imagen y devuelve la marca que la representa en el texto.
    pub fn image(&mut self, bytes: Vec<u8>, alt: &str) -> String {
        let img = match sniff(&bytes) {
            Some("tiff") => to_png(&bytes).map_or(Image::Unsupported, |bytes| Image::Data { bytes, ext: "png", alt: clean_alt(alt) }),
            Some(ext) => Image::Data { bytes, ext, alt: clean_alt(alt) },
            None => Image::Unsupported,
        };
        self.mark(img)
    }

    pub fn remote_image(&mut self, url: &str, alt: &str) -> String {
        self.mark(Image::Remote { url: url.into(), alt: clean_alt(alt) })
    }

    /// Escribe el documento (y sus imágenes, si se referencian) en disco.
    pub fn save(&self, out: &Path, mode: ImageMode) -> Result<(), Error> {
        if let Some(dir) = out.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let stem = out.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let dir_name = format!("{stem}_artifacts");
        let dir = out.with_file_name(&dir_name);
        let md = self.render(&mut |i, img| match (img, mode) {
            (_, ImageMode::Placeholder) | (Image::Unsupported, _) => Ok(PLACEHOLDER.into()),
            (Image::Remote { url, alt }, _) => Ok(format!("![{alt}]({})", url.replace(' ', "%20").replace(')', "%29"))),
            (Image::Data { bytes, ext, alt }, ImageMode::Embedded) => {
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                Ok(format!("![{alt}](data:{};base64,{data})", mime(ext)))
            }
            (Image::Data { bytes, ext, alt }, ImageMode::Referenced) => {
                std::fs::create_dir_all(&dir)?;
                let name = format!("image_{i:06}.{ext}");
                std::fs::write(dir.join(&name), bytes)?;
                Ok(format!("![{alt}]({}/{name})", utf8_percent_encode(&dir_name, URL_UNSAFE)))
            }
        })?;
        // Se escribe aparte y se renombra: nunca queda un .md a medias.
        let tmp = out.with_file_name(format!(".{stem}.md.tmp"));
        std::fs::write(&tmp, md)?;
        std::fs::rename(&tmp, out).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        Ok(())
    }

    /// Markdown con las imágenes como marcadores; útil para pruebas y vistas previas.
    pub fn to_markdown(&self) -> String {
        self.render(&mut |_, _| Ok(PLACEHOLDER.into())).unwrap_or_default()
    }

    fn render(&self, link: &mut dyn FnMut(usize, &Image) -> Result<String, Error>) -> Result<String, Error> {
        let mut out = String::new();
        let mut widths: Vec<usize> = Vec::new();
        let mut prev_item = false;
        for b in &self.blocks {
            let item = matches!(b, Block::Item { .. });
            if !out.is_empty() {
                out.push_str(if item && prev_item { "\n" } else { "\n\n" });
            }
            if !item {
                widths.clear();
            }
            prev_item = item;
            match b {
                Block::Heading(l, t) => {
                    out.push_str(&"#".repeat((*l).clamp(1, 6) as usize));
                    out.push(' ');
                    out.push_str(&one_line(t));
                }
                Block::Paragraph(t) => out.push_str(&guard_start(t.trim())),
                Block::Item { level, number, text } => {
                    let level = (*level).min(widths.len());
                    widths.truncate(level);
                    let marker = number.map_or("- ".to_string(), |n| format!("{n}. "));
                    let indent: usize = widths.iter().sum();
                    let pad = " ".repeat(indent + marker.len());
                    out.push_str(&" ".repeat(indent));
                    out.push_str(&marker);
                    for (i, l) in text.trim().split('\n').enumerate() {
                        if i > 0 {
                            out.push('\n');
                            out.push_str(if l.trim().is_empty() { "" } else { &pad });
                        }
                        out.push_str(l);
                    }
                    widths.push(marker.len());
                }
                Block::Table(rows) => out.push_str(&table(rows)),
                Block::Code(t) => {
                    let fence = if t.contains("```") { "~~~~" } else { "```" };
                    out.push_str(&format!("{fence}\n{}\n{fence}", t.trim_end().trim_start_matches('\n')));
                }
                Block::Quote(t) => out.push_str(&format!("> {}", t.trim().replace('\n', "\n> "))),
                Block::Rule => out.push_str("---"),
                Block::Raw(t) => out.push_str(t.trim_end()),
            }
        }
        out.push('\n');
        self.resolve(&out, link)
    }

    fn resolve(&self, md: &str, link: &mut dyn FnMut(usize, &Image) -> Result<String, Error>) -> Result<String, Error> {
        let mut out = String::with_capacity(md.len());
        let mut rest = md;
        while let Some(a) = rest.find(MARK_OPEN) {
            out.push_str(&rest[..a]);
            rest = &rest[a + MARK_OPEN.len_utf8()..];
            let Some(z) = rest.find(MARK_CLOSE) else { break };
            if let Some((i, img)) = rest[..z].parse().ok().and_then(|i: usize| Some((i, self.images.get(i)?))) {
                out.push_str(&link(i, img)?);
            }
            rest = &rest[z + MARK_CLOSE.len_utf8()..];
        }
        out.push_str(rest);
        Ok(out)
    }
}

fn mime(ext: &str) -> &'static str {
    match ext {
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        _ => "image/png",
    }
}

fn sniff(b: &[u8]) -> Option<&'static str> {
    use image::ImageFormat as F;
    match image::guess_format(b) {
        Ok(F::Png) => Some("png"),
        Ok(F::Jpeg) => Some("jpg"),
        Ok(F::Gif) => Some("gif"),
        Ok(F::WebP) => Some("webp"),
        Ok(F::Bmp) => Some("bmp"),
        Ok(F::Tiff) => Some("tiff"),
        _ => b[..b.len().min(1024)].windows(4).any(|w| w == b"<svg").then_some("svg"),
    }
}

fn to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    encode_png(&image::load_from_memory(bytes).ok()?)
}

pub fn encode_png(img: &image::DynamicImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn clean_alt(alt: &str) -> String {
    let t = one_line(alt).replace(['[', ']'], "");
    if t.is_empty() { "Image".into() } else { t }
}

pub fn one_line(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Evita que un párrafo que empieza por `#` o `>` cambie de significado.
fn guard_start(t: &str) -> String {
    let hashes = t.bytes().take_while(|b| *b == b'#').count();
    if t.starts_with('>') || ((1..=6).contains(&hashes) && t[hashes..].starts_with(' ')) { format!("\\{t}") } else { t.into() }
}

fn table(rows: &[Vec<String>]) -> String {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = String::new();
    for (i, r) in rows.iter().enumerate() {
        out.push('|');
        for c in 0..cols {
            let cell = r.get(c).map(|t| one_line(t).replace('|', "\\|")).unwrap_or_default();
            out.push_str(&format!(" {cell} |"));
        }
        out.push('\n');
        if i == 0 {
            out.push('|');
            out.push_str(&" --- |".repeat(cols));
            out.push('\n');
        }
    }
    out.trim_end().into()
}

/// Escapa los caracteres que Markdown interpretaría, con el mínimo ruido.
pub fn esc(text: &str) -> String {
    let c: Vec<char> = text.chars().filter(|c| !matches!(*c, MARK_OPEN | MARK_CLOSE | '\u{AD}' | '\0')).collect();
    let mut out = String::with_capacity(text.len());
    let word = |i: Option<usize>| i.and_then(|i| c.get(i)).is_some_and(|c| c.is_alphanumeric());
    for (i, &ch) in c.iter().enumerate() {
        let next = c.get(i + 1);
        let escape = match ch {
            '\\' => next.is_some_and(|n| n.is_ascii_punctuation()),
            '*' | '`' => true,
            '_' => !(word(i.checked_sub(1)) && word(Some(i + 1))),
            '<' => next.is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')),
            ']' => next == Some(&'('),
            '~' => next == Some(&'~') || (i > 0 && c[i - 1] == '~'),
            _ => false,
        };
        if escape {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Un tramo de texto con formato uniforme.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub fmt: Fmt,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fmt {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    /// El texto ya es Markdown (marcas de imagen, fórmulas, notas).
    pub raw: bool,
}

impl Run {
    pub fn raw(text: impl Into<String>) -> Self {
        Run { text: text.into(), fmt: Fmt { raw: true, ..Default::default() } }
    }
}

/// Une los tramos en Markdown en línea; el énfasis nunca abarca espacios.
pub fn inline(runs: &[Run]) -> String {
    let mut merged: Vec<Run> = Vec::new();
    for r in runs.iter().filter(|r| !r.text.is_empty()) {
        match merged.last_mut() {
            Some(l) if l.fmt == r.fmt => l.text.push_str(&r.text),
            // Un espacio suelto no interrumpe el tramo anterior.
            Some(l) if !r.fmt.raw && !l.fmt.raw && r.text.trim().is_empty() && r.fmt.link == l.fmt.link => l.text.push_str(&r.text),
            _ => merged.push(r.clone()),
        }
    }
    let mut out = String::new();
    for r in &merged {
        if r.fmt.raw {
            out.push_str(&r.text);
            continue;
        }
        let core = r.text.trim();
        let start = r.text.len() - r.text.trim_start().len();
        out.push_str(&r.text[..start]);
        if core.is_empty() {
            continue;
        }
        let mut t = if r.fmt.code && !core.contains('`') { format!("`{core}`") } else { esc(core) };
        let emphasised = core.chars().any(char::is_alphanumeric);
        for (on, m) in [(r.fmt.strike, "~~"), (r.fmt.italic, "*"), (r.fmt.bold, "**")] {
            if on && emphasised {
                t = t.split('\n').map(|l| if l.trim().is_empty() { l.to_string() } else { wrap(l, m) }).collect::<Vec<_>>().join("\n");
            }
        }
        if let Some(url) = &r.fmt.link {
            t = format!("[{t}]({})", url.replace(' ', "%20").replace('(', "%28").replace(')', "%29"));
        }
        // Dos marcas pegadas (`**a****b**`) no se interpretarían.
        if out.ends_with('*') && t.starts_with('*') {
            out.push('\u{200B}');
        }
        out.push_str(&t);
        out.push_str(&r.text[start + core.len()..]);
    }
    out
}

fn wrap(line: &str, m: &str) -> String {
    let core = line.trim();
    let start = line.len() - line.trim_start().len();
    format!("{}{m}{core}{m}{}", &line[..start], &line[start + core.len()..])
}

/// Tabla con celdas combinadas: el contenido se repite en todo el tramo, igual
/// que hace Docling, para que cada fila se entienda por sí sola.
#[derive(Default)]
pub struct Grid {
    cells: Vec<Vec<Option<String>>>,
}

impl Grid {
    pub fn put(&mut self, row: usize, text: String, colspan: usize, rowspan: usize) {
        self.row(row);
        let col = self.cells[row].iter().position(Option::is_none).unwrap_or(self.cells[row].len());
        for r in row..row + rowspan.clamp(1, 1000) {
            self.row(r);
            for c in col..col + colspan.clamp(1, 200) {
                let line = &mut self.cells[r];
                if line.len() <= c {
                    line.resize(c + 1, None);
                }
                line[c].get_or_insert_with(|| text.clone());
            }
        }
    }

    pub fn row(&mut self, row: usize) {
        if self.cells.len() <= row {
            self.cells.resize(row + 1, Vec::new());
        }
    }

    /// Celda ya colocada encima, para `vMerge` de Word.
    pub fn above(&self, row: usize) -> Option<String> {
        let col = self.cells.get(row).map_or(0, |r| r.iter().position(Option::is_none).unwrap_or(r.len()));
        self.cells.get(row.checked_sub(1)?)?.get(col)?.clone()
    }

    pub fn rows(self) -> Vec<Vec<String>> {
        let mut rows: Vec<Vec<String>> = self.cells.into_iter().map(|r| r.into_iter().map(Option::unwrap_or_default).collect()).collect();
        rows.retain(|r: &Vec<String>| r.iter().any(|c| !c.trim().is_empty()));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_only_what_matters() {
        assert_eq!(esc("snake_case y _x_ 2*3 <b> a<3"), "snake_case y \\_x\\_ 2\\*3 \\<b> a<3");
    }

    #[test]
    fn emphasis_never_wraps_spaces() {
        let b = Fmt { bold: true, ..Default::default() };
        let runs = [
            Run { text: "Hola ".into(), fmt: b.clone() },
            Run { text: "mundo ".into(), fmt: b },
            Run { text: "fin".into(), ..Default::default() },
        ];
        assert_eq!(inline(&runs), "**Hola mundo** fin");
    }

    #[test]
    fn nested_lists_and_spans() {
        let mut d = Doc::default();
        d.push(Block::Item { level: 0, number: Some(1), text: "a".into() });
        d.push(Block::Item { level: 1, number: None, text: "b".into() });
        let mut g = Grid::default();
        g.put(0, "x".into(), 2, 1);
        g.put(1, "1|2".into(), 1, 1);
        g.put(1, "3".into(), 1, 1);
        d.push(Block::Table(g.rows()));
        assert_eq!(d.to_markdown(), "1. a\n   - b\n\n| x | x |\n| --- | --- |\n| 1\\|2 | 3 |\n");
    }
}
