//! Acceso a paquetes ZIP con XML (OOXML, OpenDocument, EPUB) y utilidades XML.

use crate::{Error, corrupt};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::HashMap;
use std::io::{Cursor, Read};

/// Tope por entrada: protege frente a bombas ZIP.
const MAX_ENTRY: u64 = 512 << 20;

pub struct Package(zip::ZipArchive<Cursor<Vec<u8>>>);

impl Package {
    pub fn open(bytes: Vec<u8>) -> Result<Self, Error> {
        zip::ZipArchive::new(Cursor::new(bytes)).map(Package).map_err(corrupt)
    }

    pub fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let name = name.trim_start_matches('/');
        let real = if self.0.index_for_name(name).is_some() {
            name.to_owned()
        } else {
            self.0.file_names().filter_map(Result::ok).find(|n| n.eq_ignore_ascii_case(name))?.into_owned()
        };
        let mut out = Vec::new();
        self.0.by_name(&real).ok()?.take(MAX_ENTRY).read_to_end(&mut out).ok()?;
        Some(out)
    }

    pub fn text(&mut self, name: &str) -> Option<String> {
        self.bytes(name).map(|b| crate::text::decode(&b, None))
    }

    pub fn required(&mut self, name: &str) -> Result<String, Error> {
        self.text(name).ok_or_else(|| Error::Corrupt(format!("falta {name}")))
    }

    /// Relaciones OOXML de una parte: id → (tipo, destino absoluto).
    pub fn rels(&mut self, part: &str) -> HashMap<String, Rel> {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let path = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
        let Some(xml) = self.text(&path) else { return HashMap::new() };
        let Ok(doc) = parse(&xml) else { return HashMap::new() };
        doc.descendants()
            .filter(|n| n.has_tag_name_local("Relationship"))
            .filter_map(|n| {
                let external = n.attribute("TargetMode") == Some("External");
                let raw = n.attribute("Target")?;
                let target = if external { raw.to_owned() } else { resolve(dir, raw) };
                let kind = n.attribute("Type")?.rsplit('/').next()?.to_owned();
                Some((n.attribute("Id")?.to_owned(), Rel { kind, target }))
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct Rel {
    pub kind: String,
    pub target: String,
}

/// Resuelve una ruta relativa dentro del paquete.
pub fn resolve(dir: &str, target: &str) -> String {
    if let Some(abs) = target.strip_prefix('/') {
        return abs.to_owned();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for p in target.split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    parts.join("/")
}

pub fn parse(xml: &str) -> Result<Document<'_>, Error> {
    // El DTD se admite (EPUB lo usa); roxmltree limita la expansión de entidades.
    Document::parse_with_options(xml, ParsingOptions { allow_dtd: true, ..Default::default() }).map_err(corrupt)
}

/// Navegación por nombre local: los prefijos varían entre generadores.
pub trait NodeExt<'a, 'i: 'a> {
    fn has_tag_name_local(&self, name: &str) -> bool;
    fn child(&self, name: &str) -> Option<Node<'a, 'i>>;
    fn path(&self, path: &str) -> Option<Node<'a, 'i>>;
    fn attr(&self, name: &str) -> Option<&'a str>;
    fn find_all(&self, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>>;
    fn all_text(&self) -> String;
}

impl<'a, 'i: 'a> NodeExt<'a, 'i> for Node<'a, 'i> {
    fn has_tag_name_local(&self, name: &str) -> bool {
        self.is_element() && self.tag_name().name() == name
    }

    fn child(&self, name: &str) -> Option<Node<'a, 'i>> {
        self.children().find(|n| n.has_tag_name_local(name))
    }

    fn path(&self, path: &str) -> Option<Node<'a, 'i>> {
        path.split('/').try_fold(*self, |n, p| n.child(p))
    }

    fn attr(&self, name: &str) -> Option<&'a str> {
        self.attributes().find(|a| a.name() == name).map(|a| a.value())
    }

    fn find_all(&self, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
        self.descendants().filter(move |n| n.has_tag_name_local(name))
    }

    fn all_text(&self) -> String {
        self.descendants().filter(|n| n.is_text()).filter_map(|n| n.text()).collect()
    }
}
