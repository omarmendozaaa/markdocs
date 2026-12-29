//! Pruebas de extremo a extremo: archivo real → Markdown en disco.

use markdocs_engine::{CancelToken, Error, ImageMode, Options, Progress, convert};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn run_with(name: &str, opts: &Options) -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("sub/salida.md");
    convert(&fixture(name), &out, opts, &CancelToken::default(), &|_| {}).unwrap_or_else(|e| panic!("{name}: {e}"));
    (std::fs::read_to_string(&out).unwrap(), dir)
}

fn run(name: &str) -> String {
    run_with(name, &Options::default()).0
}

#[track_caller]
fn has(md: &str, parts: &[&str]) {
    let mut from = 0;
    for p in parts {
        match md[from..].find(p) {
            Some(i) => from += i + p.len(),
            None => panic!("falta, o está fuera de orden: {p:?}\n--- salida ---\n{md}"),
        }
    }
}

#[test]
fn pdf_structure() {
    let md = run("informe.pdf");
    has(
        &md,
        &[
            "# Informe anual de operaciones\n",
            "# 1. Introducción\n",
            "**texto en negrita** y *cursiva*",
            "## 1.1 Alcance\n",
            "- Primer punto de la lista\n- Segundo punto",
            "impresa y siga\n- Tercero\n1. Abrir\n2. Convertir",
            "| Producto | Unidades | Precio |\n| --- | --- | --- |\n| Teclado | 12 | 45,90 € |",
            "| Mes | Ventas | Coste | Margen |",
            "```\ndef hola(n):\n    if n:\n        print(\"hola\")\n```",
            "_artifacts/image_000000.png)",
        ],
    );
    assert!(!md.contains("Informe interno") && !md.contains("Página"), "encabezados y pies fuera:\n{md}");
}

#[test]
fn pdf_columns_read_in_order() {
    let md = run("columnas.pdf");
    has(
        &md,
        &["# Un artículo", "## Resumen", "Sección 1", "## Método", "Sección 2", "## Resultados", "Sección 3", "## Discusión", "Sección 4"],
    );
    assert!(!md.contains("| ---"), "dos columnas de prosa no son una tabla:\n{md}");
}

#[test]
fn scans_are_read_whatever_their_orientation() {
    for f in ["escaneado.pdf", "girado.tif", "invertido.jpg"] {
        has(
            &run(f),
            &[
                "# Contrato de arrendamiento",
                "don José Muñoz Peña y de otra la señora Begoña Ibáñez",
                "| Concepto | Importe | Vence |",
                "| Mantenimiento | 180,00 | 05/04/2024 |",
            ],
        );
    }
}

#[test]
fn ocr_can_be_disabled() {
    let (md, _d) = run_with("escaneado.pdf", &Options { ocr: false, ..Default::default() });
    assert!(!md.contains("Contrato"));
}

#[test]
fn word() {
    has(
        &run("manual.docx"),
        &[
            "# Manual de usuario\n",
            "## Primeros pasos\n",
            "Texto **importante** y *sutil* con snake_case.",
            "- Uno\n- Dos\n  - Anidado\n1. Primero\n2. Segundo",
            "| Combinada | Combinada | 02 |",
            "| Vertical | 21 | 22 |",
            "![Image](salida_artifacts/image_000000.png)",
        ],
    );
}

#[test]
fn powerpoint_and_impress() {
    has(&run("plan.pptx"), &["# Lanzamiento", "## Agenda", "- Punto A\n  - Detalle", "| c00 | c01 |", "> **Notas:** Recordar esto"]);
    has(&run("plan.odp"), &["## Lanzamiento", "## Agenda", "- Punto A\n  - Detalle", "| c00 | c01 |", "> **Notas:** Recordar esto"]);
}

#[test]
fn spreadsheets() {
    for f in ["datos.xlsx", "datos.ods"] {
        has(
            &run(f),
            &[
                "## Ventas",
                "| 2024-03-01 | 0.3 | TRUE |",
                "| 2024-03-02 10:30:00 | 1250 | FALSE |",
                "| Suelta |",
                "## Notas",
                "| 1 | x\\|y |",
            ],
        );
    }
    assert_eq!(run("precios.csv"), "| Artículo | Precio |\n| --- | --- |\n| Piña | 1,20 |\n| Ñame | 2,50 |\n");
}

#[test]
fn text_formats() {
    has(
        &run("manual.odt"),
        &["# Manual de usuario", "## Primeros pasos", "**importante** y *sutil*", "1. Primero\n2. Segundo", "| Vertical | 21 | 22 |"],
    );
    has(
        &run("guia.adoc"),
        &["# Guía", "## Uso", "**negrita** y [sitio](https://a.com)", "- uno\n  - dos\n1. x\n2. y", "```\nls -la\n```", "| 1 | 2 |"],
    );
    has(&run("leeme.md"), &["# Título", "![Fig](salida_artifacts/image_000000.png) y ![r](https://x.y/z.png)"]);
    has(&run("libro.epub"), &["# Informe trimestral", "- uno\n  1. a\n  2. b", "> cita"]);
}

#[test]
fn html_is_safe_and_complete() {
    let md = run("informe.html");
    has(
        &md,
        &[
            "# Informe trimestral",
            "Hola **mundo**, [enlace](https://e.com/a%20b)  \notra línea",
            "| x | 1 | 2 |\n| x | 3 | 4 |",
            "```\ncode\n  x\n```",
            "> cita",
            "![Figura](",
        ],
    );
    assert!(!md.contains("alert") && !md.contains("root:"));
}

#[test]
fn image_modes() {
    let mode = |images| run_with("manual.docx", &Options { images, ..Default::default() });
    let (md, dir) = mode(ImageMode::Embedded);
    assert!(md.contains("](data:image/png;base64,") && !dir.path().join("sub/salida_artifacts").exists());
    let (md, dir) = mode(ImageMode::Placeholder);
    assert!(md.contains("<!-- image -->") && !dir.path().join("sub/salida_artifacts").exists());
    let (_, dir) = mode(ImageMode::Referenced);
    assert!(dir.path().join("sub/salida_artifacts/image_000000.png").exists());
}

#[test]
fn bad_input_is_an_error_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("x.md");
    for ext in markdocs_engine::SUPPORTED_EXTENSIONS {
        // Los formatos de texto admiten cualquier contenido.
        if matches!(*ext, "md" | "adoc" | "asciidoc" | "html" | "htm" | "csv") {
            continue;
        }
        let f = dir.path().join(format!("roto.{ext}"));
        std::fs::write(&f, b"PK\x03\x04 esto no es un documento").unwrap();
        assert!(convert(&f, &out, &Options::default(), &CancelToken::default(), &|_| {}).is_err(), "{ext}");
    }
    assert!(matches!(
        convert(&dir.path().join("no.pdf"), &out, &Options::default(), &CancelToken::default(), &|_| {}),
        Err(Error::NotFound)
    ));
    assert!(!out.exists());
}

#[test]
fn cancelling_stops_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("x.md");
    let token = CancelToken::default();
    let inner = token.clone();
    let stop = move |p: Progress| {
        if let Progress::Converting { page: 1, .. } = p {
            inner.cancel();
        }
    };
    assert!(matches!(convert(&fixture("informe.pdf"), &out, &Options::default(), &token, &stop), Err(Error::Cancelled)));
    assert!(!out.exists());
}

#[test]
fn deeply_nested_html_does_not_crash() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("hondo.html");
    std::fs::write(&f, format!("{}fin", "<div>".repeat(20_000))).unwrap();
    let out = dir.path().join("x.md");
    convert(&f, &out, &Options::default(), &CancelToken::default(), &|_| {}).unwrap();
    assert!(std::fs::read_to_string(out).unwrap().contains("fin"));
}
