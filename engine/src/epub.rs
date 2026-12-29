//! EPUB: los capítulos en el orden de lectura del libro.

use crate::doc::Doc;
use crate::opc::{NodeExt, Package, parse, resolve};
use crate::text::unquote;
use crate::{Ctx, Error, html};
use std::cell::RefCell;
use std::collections::HashMap;

pub fn read(bytes: Vec<u8>, ctx: &Ctx) -> Result<Doc, Error> {
    let mut pkg = Package::open(bytes)?;
    if pkg.text("META-INF/rights.xml").is_some() {
        return Err(Error::Password);
    }
    let container = pkg.required("META-INF/container.xml")?;
    let opf_path = parse(&container)?
        .root()
        .find_all("rootfile")
        .next()
        .and_then(|n| n.attr("full-path"))
        .ok_or_else(|| Error::Corrupt("EPUB sin índice".into()))?
        .to_owned();
    let opf = pkg.required(&opf_path)?;
    let d = parse(&opf)?;
    let dir = opf_path.rsplit_once('/').map_or("", |p| p.0);
    let items: HashMap<&str, &str> = d.root().find_all("item").filter_map(|n| Some((n.attr("id")?, n.attr("href")?))).collect();
    let spine: Vec<String> = d
        .root()
        .find_all("itemref")
        .filter(|n| n.attr("linear") != Some("no"))
        .filter_map(|n| Some(resolve(dir, &unquote(items.get(n.attr("idref")?)?))))
        .collect();
    let mut doc = Doc::with_pages(spine.len());
    let pkg = RefCell::new(pkg);
    for (i, part) in spine.iter().enumerate() {
        ctx.page(i + 1, spine.len())?;
        let Some(src) = pkg.borrow_mut().text(part) else { continue };
        let base = part.rsplit_once('/').map_or("", |p| p.0).to_owned();
        let load = |url: &str| {
            let clean = unquote(url.split(['#', '?']).next()?);
            pkg.borrow_mut().bytes(&resolve(&base, &clean))
        };
        html::append(&mut doc, &src, &load);
    }
    Ok(doc)
}
