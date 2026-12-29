//! Motor de conversión de Markdocs: documentos a Markdown, 100 % Rust.
//!
//! ```no_run
//! use markdocs_engine::{convert, CancelToken, Options};
//! let out = convert("informe.pdf".as_ref(), "informe.md".as_ref(), &Options::default(), &CancelToken::default(), &|_| {})?;
//! println!("{} páginas, {} tablas", out.pages, out.tables);
//! # Ok::<(), markdocs_engine::Error>(())
//! ```

mod asciidoc;
mod doc;
mod docx;
mod epub;
mod html;
mod markdown;
mod ocr;
mod odf;
mod opc;
mod pdf;
mod pptx;
mod sheet;
mod text;

pub use doc::{Block, Doc};
pub use pdf::PdfPreview;

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "pdf", "docx", "pptx", "xlsx", "odt", "ods", "odp", "html", "htm", "csv", "md", "adoc", "asciidoc", "epub", "png", "jpg", "jpeg",
    "tif", "tiff", "bmp", "webp",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageMode {
    /// Archivos junto al `.md`, en `<nombre>_artifacts/`.
    #[default]
    Referenced,
    /// En base64 dentro del `.md`.
    Embedded,
    /// Solo un marcador `<!-- image -->`.
    Placeholder,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub ocr: bool,
    pub tables: bool,
    pub images: ImageMode,
}

impl Default for Options {
    fn default() -> Self {
        Options { ocr: true, tables: true, images: ImageMode::Referenced }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Loading,
    /// `total` es 0 cuando el formato no tiene páginas.
    Converting {
        page: usize,
        total: usize,
    },
    Writing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub pages: usize,
    pub tables: usize,
}

/// Señal compartida para cancelar una conversión en curso.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
pub enum Error {
    Cancelled,
    Password,
    NotFound,
    Permission,
    Unsupported(String),
    Corrupt(String),
    Internal(String),
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Cancelled => f.write_str("Conversión cancelada."),
            Error::Password => f.write_str("El documento está protegido con contraseña. Quita la protección y vuelve a intentarlo."),
            Error::NotFound => f.write_str("No se encontró el archivo. ¿Se movió o se eliminó?"),
            Error::Permission => f.write_str("Sin permiso para leer el archivo o escribir en la carpeta de salida."),
            Error::Unsupported(e) => write!(f, "Formato no admitido: .{e}"),
            Error::Corrupt(e) => write!(f, "El archivo está dañado o no es válido: {e}"),
            Error::Internal(e) => write!(f, "Error interno del motor: {e}"),
            Error::Io(e) => write!(f, "Error de lectura o escritura: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::NotFound => Error::NotFound,
            std::io::ErrorKind::PermissionDenied => Error::Permission,
            _ => Error::Io(e),
        }
    }
}

pub(crate) fn corrupt(e: impl fmt::Display) -> Error {
    Error::Corrupt(e.to_string())
}

/// Lo que cada lector necesita saber del trabajo en curso.
pub(crate) struct Ctx<'a> {
    pub opts: &'a Options,
    pub cancel: &'a CancelToken,
    pub progress: &'a (dyn Fn(Progress) + Sync),
}

impl Ctx<'_> {
    pub fn check(&self) -> Result<(), Error> {
        if self.cancel.is_cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }

    pub fn page(&self, page: usize, total: usize) -> Result<(), Error> {
        self.check()?;
        (self.progress)(Progress::Converting { page, total });
        Ok(())
    }
}

/// Convierte `input` y escribe el Markdown en `output`.
///
/// Bloquea el hilo actual. Un documento malicioso o corrupto produce un
/// [`Error`], nunca un pánico hacia quien llama.
pub fn convert(
    input: &Path,
    output: &Path,
    opts: &Options,
    cancel: &CancelToken,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<Outcome, Error> {
    let ctx = Ctx { opts, cancel, progress };
    let doc = isolated(|| read(input, &ctx))?;
    ctx.check()?;
    progress(Progress::Writing);
    doc.save(output, opts.images)?;
    Ok(Outcome { pages: doc.pages, tables: doc.tables() })
}

/// Analiza un documento sin escribir nada en disco.
pub fn parse(input: &Path, opts: &Options, cancel: &CancelToken) -> Result<Doc, Error> {
    isolated(|| read(input, &Ctx { opts, cancel, progress: &|_| {} }))
}

/// Ejecuta el análisis en un hilo con pila amplia (hay documentos con
/// anidamiento absurdo) y convierte los pánicos de los analizadores en errores.
fn isolated(f: impl FnOnce() -> Result<Doc, Error> + Send) -> Result<Doc, Error> {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("markdocs-convert".into())
            .stack_size(256 << 20)
            .spawn_scoped(s, || catch_unwind(AssertUnwindSafe(f)))?
            .join()
            .unwrap_or_else(Err)
            .unwrap_or_else(|p| {
                let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()));
                Err(Error::Internal(msg.unwrap_or_else(|| "fallo inesperado".into())))
            })
    })
}

fn read(input: &Path, ctx: &Ctx) -> Result<Doc, Error> {
    ctx.check()?;
    (ctx.progress)(Progress::Loading);
    let ext = input.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let bytes = std::fs::read(input)?;
    if matches!(ext.as_str(), "docx" | "pptx" | "xlsx") && bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        // Los OOXML cifrados van dentro de un contenedor OLE.
        return Err(Error::Password);
    }
    if ext != "pdf" {
        ctx.page(0, 0)?;
    }
    match ext.as_str() {
        "pdf" => pdf::read(bytes, ctx),
        "docx" => docx::read(bytes),
        "pptx" => pptx::read(bytes, ctx),
        "xlsx" | "ods" => sheet::read(bytes, &ext),
        "csv" => sheet::read_csv(&bytes),
        "odt" | "odp" => odf::read(bytes),
        "html" | "htm" => html::read_file(&bytes, input),
        "epub" => epub::read(bytes, ctx),
        "md" => markdown::read(&bytes, input),
        "adoc" | "asciidoc" => asciidoc::read(&bytes, input),
        "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "webp" => pdf::read_image(&bytes, ctx),
        _ => Err(Error::Unsupported(ext)),
    }
}
