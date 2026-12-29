//! AsciiDoc: el subconjunto habitual en documentación.

use crate::doc::{Block, Doc};
use crate::{Error, text};
use std::path::Path;

pub fn read(bytes: &[u8], path: &Path) -> Result<Doc, Error> {
    let src = text::decode(bytes, None);
    let lines: Vec<&str> = src.lines().map(str::trim_end).collect();
    let mut doc = Doc::default();
    let mut para: Vec<String> = Vec::new();
    let mut numbers: Vec<u32> = Vec::new();
    let mut kinds: Vec<bool> = Vec::new();
    let mut i = 0;
    let flush = |para: &mut Vec<String>, doc: &mut Doc| {
        if !para.is_empty() {
            doc.para(std::mem::take(para).join("\n"));
        }
    };
    while i < lines.len() {
        let l = lines[i];
        i += 1;
        let fence = matches!(l, "----" | "...." | "```" | "====" | "****" | "____" | "--" | "////");
        if fence {
            flush(&mut para, &mut doc);
            let end = lines[i..].iter().position(|x| *x == l).map_or(lines.len(), |p| i + p);
            let body = lines[i..end].join("\n");
            match l {
                "////" => {}
                "----" | "...." | "```" => doc.push(Block::Code(body)),
                "____" => doc.push(Block::Quote(markup(&body))),
                // Los bloques de ejemplo solo agrupan: se leen como texto normal.
                _ => {
                    let inner = read(body.as_bytes(), path)?;
                    doc.blocks.extend(inner.blocks);
                }
            }
            i = end + 1;
        } else if l.starts_with("|===") {
            flush(&mut para, &mut doc);
            let end = lines[i..].iter().position(|x| x.starts_with("|===")).map_or(lines.len(), |p| i + p);
            doc.push(Block::Table(table(&lines[i..end])));
            i = end + 1;
        } else if l.is_empty() {
            flush(&mut para, &mut doc);
            // Una línea en blanco no corta la lista si lo siguiente es otro elemento.
            if lines.get(i).is_none_or(|n| marker(n).is_none()) {
                numbers.clear();
            }
        } else if l.starts_with("//")
            || (l.starts_with(':') && l[1..].contains(':'))
            || (l.starts_with('[') && l.ends_with(']'))
            || l == "+"
        {
            // Comentarios, atributos y metadatos de bloque.
        } else if let Some((n, t)) = heading(l) {
            flush(&mut para, &mut doc);
            doc.push(Block::Heading(n, markup(t)));
        } else if let Some(rest) = l.strip_prefix("image::") {
            flush(&mut para, &mut doc);
            let (url, alt) = rest.split_once('[').unwrap_or((rest, ""));
            let alt = alt.trim_end_matches(']').split(',').next().unwrap_or("");
            let m =
                if text::is_remote(url) { Some(doc.remote_image(url, alt)) } else { text::sibling(path, url).map(|b| doc.image(b, alt)) };
            if let Some(m) = m {
                doc.para(m);
            }
        } else if l == "'''" {
            flush(&mut para, &mut doc);
            doc.push(Block::Rule);
        } else if let Some((ordered, level, t)) = marker(l) {
            flush(&mut para, &mut doc);
            numbers.resize(level + 1, 0);
            kinds.resize(level + 1, ordered);
            if std::mem::replace(&mut kinds[level], ordered) != ordered {
                numbers[level] = 0;
            }
            numbers[level] += 1;
            let mut item = t.to_owned();
            while lines
                .get(i)
                .is_some_and(|n| !n.is_empty() && marker(n).is_none() && *n != "+" && !n.starts_with("|===") && !n.starts_with("----"))
            {
                item = format!("{item} {}", lines[i].trim());
                i += 1;
            }
            doc.push(Block::Item { level, number: ordered.then_some(numbers[level]), text: markup(&item) });
        } else if let Some(t) = l.strip_prefix('.').filter(|t| t.starts_with(char::is_alphanumeric)) {
            flush(&mut para, &mut doc);
            doc.para(format!("**{}**", markup(t)));
        } else {
            let admonition =
                ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"].iter().find_map(|k| Some((k, l.strip_prefix(k)?.strip_prefix(": ")?)));
            para.push(match admonition {
                Some((k, t)) => format!("**{k}:** {}", markup(t)),
                None => markup(l.trim_end_matches(" +")),
            });
        }
    }
    flush(&mut para, &mut doc);
    Ok(doc)
}

fn heading(l: &str) -> Option<(u8, &str)> {
    let n = l.bytes().take_while(|b| *b == b'=').count();
    ((1..=6).contains(&n) && l[n..].starts_with(' ')).then(|| (n as u8, l[n..].trim()))
}

fn marker(l: &str) -> Option<(bool, usize, &str)> {
    let l = l.trim_start();
    let c = l.chars().next().filter(|c| matches!(c, '*' | '.' | '-'))?;
    let n = l.chars().take_while(|x| *x == c).count();
    let rest = l[n..].strip_prefix(' ')?;
    (n <= 5 && (c != '-' || n == 1)).then(|| (c == '.', n - 1, rest.trim()))
}

fn table(lines: &[&str]) -> Vec<Vec<String>> {
    let rows: Vec<Vec<String>> = lines
        .iter()
        .filter(|l| l.starts_with('|') || l.contains(" |"))
        .map(|l| l.trim_start_matches('|').split('|').map(|c| markup(c.trim())).collect())
        .collect();
    // Con una celda por línea, la primera línea completa marca el ancho.
    let width = rows.first().map_or(0, Vec::len);
    if width > 1 && rows.iter().skip(1).all(|r| r.len() == 1) && rows.len() > 1 {
        let cells: Vec<String> = rows.iter().skip(1).flatten().cloned().collect();
        return std::iter::once(rows[0].clone()).chain(cells.chunks(width).map(<[String]>::to_vec)).collect();
    }
    rows
}

/// Formato en línea: `*negrita*`, `_cursiva_` y `url[texto]`.
fn markup(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let boundary = |i: Option<&char>| i.is_none_or(|c| !c.is_alphanumeric());
    while i < c.len() {
        let rest: String = c[i..].iter().take(8).collect();
        let link = rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("link:");
        if link && boundary(i.checked_sub(1).and_then(|p| c.get(p))) {
            let skip = if rest.starts_with("link:") { 5 } else { 0 };
            let end = c[i..].iter().position(|x| x.is_whitespace() || *x == '[').map_or(c.len(), |p| i + p);
            let url: String = c[i + skip..end].iter().collect();
            let close = c[end..].iter().position(|x| *x == ']').map(|p| end + p).filter(|_| c.get(end) == Some(&'['));
            match close {
                Some(z) => {
                    let label: String = c[end + 1..z].iter().collect();
                    out.push_str(&format!("[{}]({url})", if label.is_empty() { &url } else { &label }));
                    i = z + 1;
                }
                None => {
                    out.push_str(&url);
                    i = end;
                }
            }
            continue;
        }
        if c[i] == '*' && boundary(i.checked_sub(1).and_then(|p| c.get(p))) && c.get(i + 1).is_some_and(|x| !x.is_whitespace() && *x != '*')
        {
            if let Some(z) = c[i + 1..].iter().position(|x| *x == '*').map(|p| i + 1 + p).filter(|z| boundary(c.get(z + 1))) {
                out.push_str(&format!("**{}**", c[i + 1..z].iter().collect::<String>()));
                i = z + 1;
                continue;
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}
