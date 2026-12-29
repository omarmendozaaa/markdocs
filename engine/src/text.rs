//! Decodificación de texto con codificación desconocida y archivos relativos.

use encoding_rs::Encoding;
use std::path::{Component, Path};

/// Decodifica según BOM, UTF-8 válido, el `charset` declarado o detección.
pub fn decode(bytes: &[u8], declared: Option<&str>) -> String {
    if let Some((enc, _)) = Encoding::for_bom(bytes) {
        return enc.decode(bytes).0.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    let enc = declared.and_then(|l| Encoding::for_label(l.as_bytes())).unwrap_or_else(|| {
        let mut d = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
        d.feed(bytes, true);
        d.guess(None, chardetng::Utf8Detection::Allow)
    });
    enc.decode(bytes).0.into_owned()
}

pub fn unquote(s: &str) -> String {
    percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
}

/// Lee un recurso relativo al documento. Un documento no puede hacer que se
/// copien archivos de fuera de su propia carpeta.
pub fn sibling(doc: &Path, rel: &str) -> Option<Vec<u8>> {
    let rel = unquote(rel.split(['?', '#']).next()?);
    let path = Path::new(&rel);
    if rel.is_empty() || path.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir)) {
        return None;
    }
    let base = doc.parent()?.canonicalize().ok()?;
    let full = base.join(path).canonicalize().ok()?;
    if !full.starts_with(&base) { None } else { std::fs::read(full).ok() }
}

pub fn is_remote(url: &str) -> bool {
    let l = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://")
}
