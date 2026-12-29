//! Markdown de entrada: se conserva tal cual, recogiendo sus imágenes locales.

use crate::doc::{Block, Doc};
use crate::{Error, text};
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::path::Path;

pub fn read(bytes: &[u8], path: &Path) -> Result<Doc, Error> {
    let src = text::decode(bytes, None).replace("\r\n", "\n");
    let mut doc = Doc::default();
    let mut out = String::new();
    let mut last = 0;
    for (ev, range) in Parser::new_ext(&src, Options::ENABLE_TABLES).into_offset_iter() {
        let Event::Start(Tag::Image { dest_url, .. }) = ev else { continue };
        if range.start < last || text::is_remote(&dest_url) || dest_url.starts_with("data:") {
            continue;
        }
        let Some(data) = text::sibling(path, &dest_url) else { continue };
        let raw = &src[range.clone()];
        let alt = raw.strip_prefix("![").and_then(|r| r.split(']').next()).unwrap_or("");
        out.push_str(&src[last..range.start]);
        out.push_str(&doc.image(data, alt));
        last = range.end;
    }
    out.push_str(&src[last..]);
    doc.push(Block::Raw(out));
    Ok(doc)
}
