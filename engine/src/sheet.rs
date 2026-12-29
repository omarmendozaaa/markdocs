//! Hojas de cálculo (.xlsx, .ods) y CSV.

use crate::doc::{Block, Doc, esc};
use crate::opc::{NodeExt, Package, parse};
use crate::{Error, corrupt, text};
use calamine::{Data, Ods, Range, Reader, Xlsx};
use std::io::Cursor;

pub fn read(bytes: Vec<u8>, ext: &str) -> Result<Doc, Error> {
    let cur = Cursor::new(&bytes[..]);
    let sheets = if ext == "ods" { load(Ods::new(cur)) } else { load(Xlsx::new(cur)) }?;
    let mut doc = Doc::with_pages(sheets.len());
    let images = if ext == "xlsx" { Package::open(bytes.clone()).map(xlsx_images).unwrap_or_default() } else { Vec::new() };
    let named = sheets.len() > 1;
    for (name, range) in &sheets {
        if named {
            doc.push(Block::Heading(2, esc(name)));
        }
        for rows in regions(range) {
            doc.push(Block::Table(rows));
        }
        for img in images.iter().filter(|(s, _)| s == name) {
            let m = doc.image(img.1.clone(), "");
            doc.para(m);
        }
    }
    Ok(doc)
}

/// Hojas en el orden del libro.
fn load<'a, R: Reader<Cursor<&'a [u8]>>>(book: Result<R, R::Error>) -> Result<Vec<(String, Range<Data>)>, Error>
where
    R::Error: std::fmt::Display,
{
    let mut book = book.map_err(office_error)?;
    let names = book.sheet_names();
    // Una hoja ilegible (gráficos, macros) no impide leer las demás.
    Ok(names.into_iter().filter_map(|n| book.worksheet_range(&n).ok().map(|r| (n, r))).collect())
}

fn office_error(e: impl std::fmt::Display) -> Error {
    let s = e.to_string();
    if s.to_lowercase().contains("password") { Error::Password } else { corrupt(s) }
}

/// Separa las tablas de una hoja: cada bloque entre filas vacías es una tabla,
/// sin las columnas que no usa.
fn regions(range: &Range<Data>) -> Vec<Vec<Vec<String>>> {
    let mut out: Vec<Vec<Vec<String>>> = Vec::new();
    let mut open = false;
    for row in range.rows() {
        let cells: Vec<String> = row.iter().map(value).collect();
        if cells.iter().all(|c| c.trim().is_empty()) {
            open = false;
            continue;
        }
        if !open {
            out.push(Vec::new());
            open = true;
        }
        out.last_mut().unwrap().push(cells);
    }
    for t in &mut out {
        let width = t.iter().map(Vec::len).max().unwrap_or(0);
        let used: Vec<usize> = (0..width).filter(|&c| t.iter().any(|r| r.get(c).is_some_and(|v| !v.trim().is_empty()))).collect();
        for r in t.iter_mut() {
            *r = used.iter().map(|&c| r.get(c).cloned().unwrap_or_default()).collect();
        }
    }
    out
}

fn value(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => esc(s),
        Data::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => number(*f),
        Data::DateTime(dt) if dt.is_datetime() => {
            let (y, mo, d, h, mi, sec, _) = dt.to_ymd_hms_milli();
            match (dt.as_f64() < 1.0, (h, mi, sec) == (0, 0, 0)) {
                // Las celdas de solo hora usan la fecha cero de Excel.
                (true, _) => format!("{h:02}:{mi:02}:{sec:02}"),
                (_, true) => format!("{y}-{mo:02}-{d:02}"),
                _ => format!("{y}-{mo:02}-{d:02} {h:02}:{mi:02}:{sec:02}"),
            }
        }
        Data::DateTime(dt) => {
            let secs = (dt.as_f64() * 86400.0).round() as i64;
            format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
        }
        Data::DateTimeIso(s) => s.strip_suffix("T00:00:00").unwrap_or(s).replace('T', " "),
        Data::DurationIso(s) => s.clone(),
        Data::Error(e) => e.to_string(),
        #[allow(unreachable_patterns)]
        other => other.to_string(),
    }
}

/// Excel guarda 15 cifras significativas: 0.1+0.2 debe verse como 0.3.
fn number(f: f64) -> String {
    if f == 0.0 || !f.is_finite() {
        return if f == 0.0 { "0".into() } else { f.to_string() };
    }
    format!("{f:.14e}").parse::<f64>().unwrap_or(f).to_string()
}

/// (hoja, imagen) de cada dibujo anclado.
fn xlsx_images(mut pkg: Package) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let Some(xml) = pkg.text("xl/workbook.xml") else { return out };
    let rels = pkg.rels("xl/workbook.xml");
    let Ok(d) = parse(&xml) else { return out };
    for s in d.root().find_all("sheet") {
        let id = s.attributes().find(|a| a.name() == "id" && a.namespace().is_some()).map(|a| a.value());
        let Some(sheet) = id.and_then(|i| rels.get(i)) else { continue };
        for drawing in pkg.rels(&sheet.target).into_values().filter(|r| r.kind == "drawing") {
            let mut media: Vec<_> = pkg.rels(&drawing.target).into_values().filter(|r| r.kind == "image").collect();
            media.sort_by(|a, b| a.target.cmp(&b.target));
            for m in media {
                if let Some(b) = pkg.bytes(&m.target) {
                    out.push((s.attr("name").unwrap_or("").to_owned(), b));
                }
            }
        }
    }
    out
}

pub fn read_csv(bytes: &[u8]) -> Result<Doc, Error> {
    let src = text::decode(bytes, None);
    let src = src.trim_start_matches('\u{FEFF}');
    // El separador bueno es el que da más columnas de forma constante.
    let best = [b',', b';', b'\t', b'|']
        .into_iter()
        .max_by_key(|d| {
            let widths: Vec<usize> = records(src, *d).take(50).map(|r| r.len()).collect();
            let first = widths.first().copied().unwrap_or(0);
            let same = widths.iter().filter(|w| **w == first).count();
            if first < 2 { 0 } else { same * 1000 / widths.len() * 100 + first.min(99) }
        })
        .unwrap_or(b',');
    let rows: Vec<Vec<String>> = records(src, best)
        .map(|r| r.iter().map(|c| esc(c.trim())).collect())
        .filter(|r: &Vec<String>| r.iter().any(|c| !c.is_empty()))
        .collect();
    let mut doc = Doc::default();
    doc.push(Block::Table(rows));
    Ok(doc)
}

fn records(src: &str, delim: u8) -> impl Iterator<Item = csv::StringRecord> {
    csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(false)
        .flexible(true)
        .from_reader(src.as_bytes())
        .into_records()
        .filter_map(Result::ok)
}
