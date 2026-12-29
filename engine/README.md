# markdocs-engine

Convierte PDF, DOCX, PPTX, XLSX, ODT/ODS/ODP, HTML, EPUB, CSV, AsciiDoc, Markdown e imágenes a Markdown. Todo en Rust, sin Python, sin procesos externos y sin conexión: los modelos de OCR (31 MB) van dentro del binario.

## Uso

```bash
cargo run --release -- documento.pdf                 # documento.md al lado
cargo run --release -- -o salida --images embedded *.docx
```

```rust,no_run
use markdocs_engine::{CancelToken, Options, convert};
use std::path::Path;

let result = convert(
    Path::new("informe.pdf"),
    Path::new("informe.md"),
    &Options::default(),
    &CancelToken::default(),
    &|progress| println!("{progress:?}"),
)?;
println!("{} páginas, {} tablas", result.pages, result.tables);
# Ok::<(), markdocs_engine::Error>(())
```

## Cómo está hecho

| Archivo | Contenido |
| --- | --- |
| `src/doc.rs` | Documento intermedio al que se traduce todo formato |
| `src/pdf/` | Texto y trazos del PDF ([hayro](https://github.com/LaurenzV/hayro)), orden de lectura, títulos, listas y tablas |
| `src/ocr.rs` | Detección, orientación y lectura de texto con PP-OCRv6 sobre [rten](https://github.com/robertknight/rten) |
| `src/docx.rs`, `pptx.rs`, `sheet.rs`, `odf.rs`, `epub.rs`, `html.rs`, `asciidoc.rs` | Un lector por formato |
| `src/markdown.rs` | Escritura del Markdown |

La estructura de un PDF (columnas, títulos, tablas) se deduce con reglas sobre la posición y el tamaño del texto y las líneas dibujadas, no con un modelo neuronal. Es inmediato en PDF digitales, pero en maquetaciones muy irregulares o tablas complejas sin bordes puede equivocarse.

No se extraen gráficos ni SmartArt de Office, y los PDF con contraseña no se pueden abrir.

## Llevarlo a su propio repositorio

La carpeta no depende del resto del proyecto. Para separarla conservando su historial:

```bash
git subtree split --prefix=engine -b engine-solo
git push git@github.com:USUARIO/markdocs-engine.git engine-solo:main
```

Después, en `app/Cargo.toml`, cambia `path = "../engine"` por `git = "https://github.com/USUARIO/markdocs-engine"`, y copia al nuevo `Cargo.toml` los `[profile]` del raíz: sin optimizar, el OCR es decenas de veces más lento.

## Licencia

[MIT](LICENSE). Los modelos de `models/` son de PaddleOCR/RapidOCR, con licencia [Apache-2.0](models/LICENSE).
