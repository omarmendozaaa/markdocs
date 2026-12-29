//! La biblioteca: carpetas, archivos y ajustes. Quitar algo de aquí nunca
//! borra nada del disco.

use crate::model::{Data, Folder, LibFile, Status};
use markdocs_engine::SUPPORTED_EXTENSIONS;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const QUICK_FOLDER: &str = "Conversión rápida";
const SAVE_DELAY_MS: u128 = 300;

pub struct Library {
    pub data: Data,
    file: PathBuf,
    dirty: Option<Instant>,
    /// Cambia con cada modificación; permite recalcular vistas solo entonces.
    pub revision: u64,
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

fn new_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{nanos:x}-{:x}-{:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

fn ext_of(p: &Path) -> String {
    p.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn supported(p: &Path) -> bool {
    SUPPORTED_EXTENSIONS.contains(&ext_of(p).as_str())
}

fn stem(name: &str) -> String {
    Path::new(name).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Nombre válido como carpeta en los tres sistemas.
fn sanitize(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_end_matches(['.', ' ']).trim();
    if clean.is_empty() { "Carpeta".into() } else { clean.into() }
}

/// Algo que el usuario quiere añadir, ya leído del disco.
pub struct Found {
    pub root: PathBuf,
    pub is_dir: bool,
    files: Vec<LibFile>,
}

/// Lee del disco lo que hay en `paths`. Puede tardar: se llama fuera del hilo
/// de la interfaz.
pub fn gather(paths: &[PathBuf]) -> Vec<Found> {
    let mut out = Vec::new();
    for p in paths {
        let is_dir = p.is_dir();
        let mut files = Vec::new();
        if is_dir {
            scan(p, Path::new(""), &mut files);
        } else if p.is_file() && supported(p) {
            files.extend(entry(p.clone(), PathBuf::new()));
        }
        if is_dir || !files.is_empty() {
            out.push(Found { root: p.clone(), is_dir, files });
        }
    }
    out
}

fn entry(path: PathBuf, rel_dir: PathBuf) -> Option<LibFile> {
    let meta = std::fs::metadata(&path).ok()?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    Some(LibFile {
        id: new_id(),
        name: path.file_name()?.to_string_lossy().into_owned(),
        ext: ext_of(&path),
        size: meta.len(),
        mtime: mtime.map_or(0.0, |d| d.as_millis() as f64),
        rel_dir,
        path,
        added_at: now_ms(),
        ..Default::default()
    })
}

fn scan(dir: &Path, rel: &Path, out: &mut Vec<LibFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n.starts_with('.') || n == "node_modules" || n.ends_with("_artifacts") {
            continue;
        }
        // `file_type` no sigue enlaces: así un enlace circular no es un bucle.
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            scan(&e.path(), &rel.join(&name), out);
        } else if kind.is_file() && supported(&e.path()) {
            out.extend(entry(e.path(), rel.to_owned()));
        }
    }
}

impl Library {
    pub fn load(file: PathBuf, output_root: PathBuf) -> Library {
        let mut data: Data = match std::fs::read(&file) {
            Ok(raw) => serde_json::from_slice(&raw).unwrap_or_else(|_| {
                // Ilegible: se aparta en vez de sobrescribirla.
                let _ = std::fs::rename(&file, file.with_extension("json.bak"));
                Data::default()
            }),
            Err(_) => Data::default(),
        };
        data.version = 1;
        if data.settings.output_root.as_os_str().is_empty() {
            data.settings.output_root = output_root;
        }
        for f in data.files.iter_mut().filter(|f| f.status.busy()) {
            f.status = if f.output_path.is_some() { Status::Done } else { Status::Pending };
        }
        Library { data, file, dirty: None, revision: 1 }
    }

    pub fn touch(&mut self) {
        self.revision += 1;
        self.dirty.get_or_insert_with(Instant::now);
    }

    /// Guarda si hay cambios asentados. Devuelve `true` si queda algo por guardar.
    pub fn autosave(&mut self) -> bool {
        match self.dirty {
            Some(t) if t.elapsed().as_millis() >= SAVE_DELAY_MS => {
                self.flush();
                false
            }
            d => d.is_some(),
        }
    }

    pub fn flush(&mut self) {
        if self.dirty.take().is_none() {
            return;
        }
        let write = || -> std::io::Result<()> {
            if let Some(d) = self.file.parent() {
                std::fs::create_dir_all(d)?;
            }
            let tmp = self.file.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&self.data)?)?;
            std::fs::rename(&tmp, &self.file)
        };
        if let Err(e) = write() {
            eprintln!("No se pudo guardar la biblioteca: {e}");
        }
    }

    pub fn file(&self, id: &str) -> Option<&LibFile> {
        self.data.files.iter().find(|f| f.id == id)
    }

    pub fn file_mut(&mut self, id: &str) -> Option<&mut LibFile> {
        self.touch();
        self.data.files.iter_mut().find(|f| f.id == id)
    }

    pub fn folder(&self, id: &str) -> Option<&Folder> {
        self.data.folders.iter().find(|f| f.id == id)
    }

    pub fn folder_mut(&mut self, id: &str) -> Option<&mut Folder> {
        self.touch();
        self.data.folders.iter_mut().find(|f| f.id == id)
    }

    pub fn create_folder(&mut self, name: &str, beside: bool) -> String {
        let base = if name.trim().is_empty() { "Carpeta nueva" } else { name.trim() };
        let taken: HashSet<String> = self.data.folders.iter().map(|f| f.name.to_lowercase()).collect();
        let name = std::iter::once(base.to_owned())
            .chain((2..).map(|i| format!("{base} ({i})")))
            .find(|n| !taken.contains(&n.to_lowercase()))
            .unwrap_or_default();
        let output_dir = (!beside).then(|| self.data.settings.output_root.join(sanitize(&name)));
        let id = new_id();
        self.data.folders.push(Folder { id: id.clone(), name, output_dir, created_at: now_ms() });
        self.touch();
        id
    }

    pub fn delete_folder(&mut self, id: &str) {
        self.data.files.retain(|f| f.folder_id != id);
        self.data.folders.retain(|f| f.id != id);
        self.touch();
    }

    fn add_files(&mut self, folder: &str, files: Vec<LibFile>) {
        let mut known: HashSet<PathBuf> = self.data.files.iter().filter(|f| f.folder_id == folder).map(|f| f.path.clone()).collect();
        for mut f in files {
            if known.insert(f.path.clone()) {
                f.folder_id = folder.into();
                self.data.files.push(f);
            }
        }
        self.touch();
    }

    /// Añade archivos y carpetas. Con carpeta destino todo va a ella; sin
    /// destino, cada carpeta se importa aparte y los archivos sueltos van a
    /// «Conversión rápida». Devuelve la carpeta que conviene mostrar.
    pub fn add(&mut self, found: Vec<Found>, folder: Option<&str>) -> Option<String> {
        let target = folder.filter(|id| self.folder(id).is_some()).map(str::to_owned);
        let mut shown = target.clone();
        let mut loose = Vec::new();
        for mut f in found {
            let name = f.root.file_name().unwrap_or(f.root.as_os_str()).to_owned();
            match &target {
                _ if !f.is_dir => loose.append(&mut f.files),
                Some(t) => {
                    for x in &mut f.files {
                        x.rel_dir = Path::new(&name).join(&x.rel_dir);
                    }
                    self.add_files(t, f.files);
                }
                None => {
                    let id = self.create_folder(&name.to_string_lossy(), false);
                    self.add_files(&id, f.files);
                    shown = Some(id);
                }
            }
        }
        if !loose.is_empty() {
            let t = target.unwrap_or_else(|| {
                let quick = self.data.folders.iter().find(|f| f.name == QUICK_FOLDER && f.output_dir.is_none()).map(|f| f.id.clone());
                quick.unwrap_or_else(|| self.create_folder(QUICK_FOLDER, true))
            });
            self.add_files(&t, loose);
            shown = Some(t);
        }
        shown
    }

    pub fn remove_files(&mut self, ids: &[String]) {
        self.data.files.retain(|f| !ids.contains(&f.id));
        self.touch();
    }

    pub fn move_files(&mut self, ids: &[String], folder: &str) {
        if self.folder(folder).is_none() {
            return;
        }
        let mut there: HashSet<PathBuf> = self.data.files.iter().filter(|f| f.folder_id == folder).map(|f| f.path.clone()).collect();
        for f in self.data.files.iter_mut().filter(|f| ids.contains(&f.id) && f.folder_id != folder) {
            if there.insert(f.path.clone()) {
                f.folder_id = folder.into();
                f.rel_dir = PathBuf::new();
            }
        }
        self.touch();
    }

    pub fn output_path(&self, file: &LibFile) -> PathBuf {
        let beside = file.path.parent().unwrap_or(Path::new(""));
        let out_dir = self.folder(&file.folder_id).and_then(|f| f.output_dir.as_ref());
        let dir = out_dir.map_or(beside.to_owned(), |d| d.join(&file.rel_dir));
        let own = stem(&file.name);
        // `a.pdf` y `a.docx` darían el mismo `a.md`.
        let clash = self.data.files.iter().any(|o| {
            o.id != file.id
                && o.folder_id == file.folder_id
                && stem(&o.name).to_lowercase() == own.to_lowercase()
                && if out_dir.is_some() { o.rel_dir == file.rel_dir } else { o.path.parent() == Some(beside) }
        });
        let out = dir.join(format!("{}.md", if clash { &file.name } else { &own }));
        // Nunca se pisa un original, ni el propio ni otro de la biblioteca.
        let original = |p: &Path| p == file.path || self.data.files.iter().any(|o| o.path == p);
        if original(&out) { dir.join(format!("{}.markdocs.md", if clash { &file.name } else { &own })) } else { out }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib(dir: &Path) -> Library {
        Library::load(dir.join("datos/library.json"), dir.join("salida"))
    }

    fn write(p: PathBuf) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "x").unwrap();
        p
    }

    #[test]
    fn imports_tree_and_mirrors_it_in_output() {
        let d = tempfile::tempdir().unwrap();
        let docs = d.path().join("docs");
        write(docs.join("a.pdf"));
        write(docs.join("sub/b.docx"));
        write(docs.join("sub/ignorar.exe"));
        write(docs.join("a_artifacts/i.png"));
        write(docs.join(".oculto/c.pdf"));
        let mut l = lib(d.path());
        let id = l.add(gather(&[docs]), None).unwrap();
        assert_eq!(l.folder(&id).unwrap().name, "docs");
        let outs: Vec<PathBuf> = l.data.files.iter().map(|f| l.output_path(f)).collect();
        assert_eq!(outs, [d.path().join("salida/docs/a.md"), d.path().join("salida/docs/sub/b.md")]);
    }

    #[test]
    fn output_never_clashes_nor_overwrites_originals() {
        let d = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = ["a.pdf", "a.docx", "n.md"].iter().map(|n| write(d.path().join(n))).collect();
        let mut l = lib(d.path());
        let id = l.add(gather(&paths), None).unwrap();
        assert_eq!(l.folder(&id).unwrap().name, QUICK_FOLDER);
        let outs: Vec<String> = l.data.files.iter().map(|f| l.output_path(f).file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(outs, ["a.pdf.md", "a.docx.md", "n.markdocs.md"]);
        // Repetir no duplica.
        l.add(gather(&paths), None);
        assert_eq!((l.data.files.len(), l.data.folders.len()), (3, 1));
    }

    #[test]
    fn reads_the_electron_library() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("library.json");
        std::fs::write(
            &f,
            r#"{"version":1,"folders":[{"id":"f1","name":"Demo","outputDir":null,"createdAt":1}],
              "files":[{"id":"a","folderId":"f1","path":"/x/a.pdf","name":"a.pdf","ext":"pdf","size":3,"mtime":1763340000123.456,"relDir":"","status":"converting","stage":"loading","addedAt":1}],
              "settings":{"outputRoot":"/salida","theme":"dark","options":{"ocr":false,"tables":true,"images":"embedded"}}}"#,
        )
        .unwrap();
        let mut l = Library::load(f.clone(), "/otra".into());
        assert_eq!(l.data.settings.theme, crate::model::Theme::Dark);
        assert!(!l.data.settings.options.ocr);
        assert_eq!(l.data.settings.output_root, PathBuf::from("/salida"));
        assert_eq!(l.data.files[0].status, Status::Pending);
        l.touch();
        l.flush();
        let again = Library::load(f, "/otra".into());
        assert_eq!((again.data.files.len(), again.data.folders[0].name.as_str()), (1, "Demo"));
    }

    #[test]
    fn unreadable_library_is_kept_aside() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("library.json");
        std::fs::write(&f, "{roto").unwrap();
        assert!(Library::load(f, "/o".into()).data.files.is_empty());
        assert_eq!(std::fs::read_to_string(d.path().join("library.json.bak")).unwrap(), "{roto");
    }
}
