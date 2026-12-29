# Markdocs

Aplicación de escritorio para **Linux, macOS y Windows** que convierte tus documentos a **Markdown** sin que salgan de tu equipo. Es un programa nativo en Rust: un solo ejecutable, con el motor de conversión y el OCR dentro.

![Markdocs](docs/screenshot.png)

## Qué hace

- **Convierte** PDF, DOCX, XLSX, PPTX, ODT/ODS/ODP, HTML, CSV, AsciiDoc, EPUB e imágenes (PNG, JPG, TIFF, BMP, WEBP) a Markdown.
- **Carpetas**: crea carpetas de proyecto para agrupar archivos, o importa una carpeta completa del equipo (con subcarpetas; la salida replica la estructura).
- **Un archivo o muchos**: selecciona archivos sueltos, o deja la selección vacía para convertir todo lo pendiente de la carpeta.
- **Arrastrar y soltar** archivos y carpetas en cualquier parte de la ventana.
- **OCR** para páginas escaneadas y **reconstrucción de tablas**.
- **Imágenes** referenciadas como archivos, incrustadas en base64 u omitidas.
- **Vista previa** del original junto al Markdown (renderizado o código), copiar al portapapeles y mostrar el archivo en su carpeta.
- **Cola de conversión** con cancelación y reintento; tema claro y oscuro.
- **Local**: no hay nada más que instalar y nunca necesita internet.

## Instalación

Descarga el paquete de tu sistema desde [Releases](https://github.com/omarmendozaaa/markdocs/releases):

| Sistema | Archivo | Notas |
| --- | --- | --- |
| Linux (x64) | `Markdocs-x.y.z-linux-x86_64.AppImage` | `chmod +x` y ejecútalo. También hay un `.tar.gz`. Requiere glibc 2.35 o posterior (Ubuntu 22.04+). |
| macOS (Apple Silicon) | `Markdocs-x.y.z-mac-arm64.dmg` | Ver nota sobre apps sin firmar. |
| macOS (Intel) | `Markdocs-x.y.z-mac-x64.dmg` | Ver nota sobre apps sin firmar. |
| Windows 10/11 (x64) | `Markdocs-x.y.z-win-x64.exe` | Se instala solo para tu usuario. SmartScreen: «Más información» → «Ejecutar de todas formas». |

Los paquetes **no están firmados**. En macOS, tras copiar la app a Aplicaciones, quita la cuarentena con `xattr -cr /Applications/Markdocs.app` (o clic derecho → Abrir).

### Si vienes de la versión 0.x

Tu biblioteca, carpetas y ajustes se conservan. El motor anterior (Python y Docling, unos 2 GB) ya no se usa: **Ajustes → Eliminar motor antiguo** libera ese espacio.

## Cómo funciona

```
app/      Interfaz nativa (egui) · biblioteca · cola de conversión
  │
  └── engine/   Motor: lee cada formato, reconstruye la estructura y escribe Markdown
                (crate independiente, también utilizable desde la terminal)
```

- El motor lee los PDF directamente; solo pasa por OCR las páginas o imágenes sin texto. Un PDF digital tarda décimas de segundo y una página escaneada, unos segundos.
- Las carpetas de Markdocs son listas de archivos: quitar un archivo o una carpeta en la app **nunca borra nada del disco**.
- Por defecto los `.md` se guardan en `Documentos/Markdocs/<carpeta>`; se puede cambiar por carpeta o guardar junto a cada original.
- La biblioteca y los ajustes están en `library.json`, dentro de `~/.config/Markdocs` (Linux), `~/Library/Application Support/Markdocs` (macOS) o `%APPDATA%\Markdocs` (Windows). La variable `MARKDOCS_USER_DATA` permite usar otra carpeta.

## Desarrollo

Solo hace falta [Rust](https://rustup.rs/) 1.95 o posterior. Es igual en los tres sistemas.

```bash
cargo run                                      # la app
cargo run -p markdocs-engine -- documento.pdf  # el motor, desde la terminal
cargo test --workspace                         # motor e interfaz, sin abrir ventanas
```

`MARKDOCS_SHOTS=<carpeta> cargo test -p markdocs` guarda además capturas de cada pantalla.

Generar el paquete de tu sistema, en `dist/`:

```bash
cargo build --release -p markdocs --target <target>
packaging/linux.sh <target>     # AppImage y tar.gz
packaging/macos.sh <target>     # dmg
makensis -DVERSION=x.y.z "-DBINARY=..\target\<target>\release\markdocs.exe" packaging/windows.nsi
```

Cada push a `main` prueba y compila los paquetes de Linux, macOS (Apple Silicon e Intel) y Windows en GitHub Actions; una etiqueta `v*` los publica además en un Release.

### Estructura

| Ruta | Contenido |
| --- | --- |
| `app/src/ui` | Pantallas y paneles |
| `app/src/library.rs`, `queue.rs` | Biblioteca y cola |
| `app/src/mdview.rs`, `pages.rs` | Visores de Markdown y de PDF |
| `engine` | [Motor de conversión](engine/README.md), listo para moverse a su propio repositorio |
| `packaging` | Instaladores de cada sistema |

## Limitaciones conocidas

- La estructura de los PDF (columnas, títulos, tablas) se deduce con reglas, no con los modelos neuronales que usaba Docling. En documentos corrientes funciona bien y es mucho más rápido; en maquetaciones irregulares o tablas complejas sin bordes puede equivocarse más.
- El OCR cubre los idiomas de alfabeto latino y el chino, pero no reconoce el signo «¡».
- No se extraen gráficos ni SmartArt de los documentos de Office.
- Los PDF protegidos con contraseña no se pueden convertir.
- En Linux con Wayland la app usa XWayland, porque la biblioteca de ventanas aún no admite arrastrar archivos en Wayland. `MARKDOCS_WAYLAND=1` fuerza Wayland nativo, sin arrastrar y soltar.

## Licencia

[MIT](LICENSE). Los modelos de OCR y las fuentes tienen sus propias licencias: ver [THIRD-PARTY.md](THIRD-PARTY.md).
