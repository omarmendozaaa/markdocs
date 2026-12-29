//! Línea de comandos del motor: `markdocs-engine entrada... [-o carpeta]`.

use markdocs_engine::{CancelToken, ImageMode, Options, Progress, convert};
use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "Convierte documentos a Markdown.

Uso: markdocs-engine [opciones] <archivo>...

  -o, --out <carpeta>    Carpeta de salida (por defecto, junto a cada archivo)
      --images <modo>    referenced | embedded | placeholder
      --no-ocr           No reconocer texto en páginas escaneadas
      --no-tables        No reconstruir tablas de PDF e imágenes
  -V, --version          Versión
  -h, --help             Esta ayuda";

fn main() -> ExitCode {
    let mut opts = Options::default();
    let mut out: Option<PathBuf> = None;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut args = std::env::args_os().skip(1);
    let fail = |m: &str| {
        eprintln!("{m}\n\n{HELP}");
        ExitCode::from(2)
    };
    while let Some(a) = args.next() {
        match a.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return ExitCode::SUCCESS;
            }
            Some("-V" | "--version") => {
                println!("markdocs-engine {}", markdocs_engine::VERSION);
                return ExitCode::SUCCESS;
            }
            Some("-o" | "--out") => match args.next() {
                Some(d) => out = Some(d.into()),
                None => return fail("Falta la carpeta de salida."),
            },
            Some("--images") => {
                opts.images = match args.next().as_deref().and_then(|s| s.to_str()) {
                    Some("referenced") => ImageMode::Referenced,
                    Some("embedded") => ImageMode::Embedded,
                    Some("placeholder") => ImageMode::Placeholder,
                    _ => return fail("Modo de imágenes no válido."),
                }
            }
            Some("--no-ocr") => opts.ocr = false,
            Some("--no-tables") => opts.tables = false,
            Some(o) if o.starts_with('-') && o.len() > 1 => return fail(&format!("Opción desconocida: {o}")),
            _ => files.push(a.into()),
        }
    }
    if files.is_empty() {
        return fail("Indica al menos un archivo.");
    }
    let mut failed = false;
    for f in files {
        let mut name = f.file_stem().unwrap_or_default().to_owned();
        name.push(".md");
        let mut dest = out.as_ref().map_or_else(|| f.with_file_name(&name), |d| d.join(&name));
        if dest == f {
            dest = f.with_extension("markdocs.md");
        }
        let started = std::time::Instant::now();
        let progress = |p: Progress| {
            if let Progress::Converting { page, total } = p
                && total > 1
            {
                eprint!("\r{}: página {page} de {total}", f.display());
            }
        };
        match convert(&f, &dest, &opts, &CancelToken::default(), &progress) {
            Ok(r) => eprintln!(
                "\r{} → {} ({} págs., {} tablas, {:.1} s)",
                f.display(),
                dest.display(),
                r.pages,
                r.tables,
                started.elapsed().as_secs_f32()
            ),
            Err(e) => {
                eprintln!("\r{}: {e}", f.display());
                failed = true;
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}
