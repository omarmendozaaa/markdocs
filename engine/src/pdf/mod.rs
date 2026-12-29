//! PDF e imágenes: extracción de texto con posición, OCR donde haga falta y
//! reconstrucción de la estructura (ver [`layout`]).

mod extract;
mod layout;
mod table;

use crate::doc::{Doc, encode_png};
use crate::ocr::{Ocr, OcrPage};
use crate::{Ctx, Error, ImageMode};
use extract::{Bbox, Page, Word};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::{DynamicImage, RgbImage, RgbaImage};

/// 200 ppp: suficiente para letra pequeña sin disparar el tiempo de OCR.
const OCR_SCALE: f32 = 200.0 / 72.0;
/// Las figuras se recortan al doble de la resolución de la página, como Docling.
const FIGURE_SCALE: f32 = 2.0;

fn open(bytes: Vec<u8>) -> Result<Pdf, Error> {
    Pdf::new(bytes).map_err(|e| match e {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Error::Password,
        LoadPdfError::Decryption(_) => Error::Corrupt("cifrado no admitido".into()),
        LoadPdfError::Invalid => Error::Corrupt("no es un PDF legible".into()),
    })
}

pub fn read(bytes: Vec<u8>, ctx: &Ctx) -> Result<Doc, Error> {
    let pdf = open(bytes)?;
    let pages = pdf.pages();
    let total = pages.len();
    if total == 0 {
        return Err(Error::Corrupt("el PDF no tiene páginas".into()));
    }
    let mut doc = Doc::with_pages(total);
    let cache = RenderCache::new();
    let mut fonts = extract::Fonts::new();
    let mut parsed = Vec::with_capacity(total);
    for (i, page) in pages.iter().enumerate() {
        ctx.page(i + 1, total)?;
        let mut p = extract::page(&pdf, page, &mut fonts);
        let raster = |scale: f32| {
            let (w, h) = page.render_dimensions();
            // Los planos enormes se limitan a un tamaño razonable.
            let scale = scale.min(6000.0 / w.max(h).max(1.0));
            let s = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
            let pm = render(page, &cache, &InterpreterSettings::default(), &RenderSettings::default(), &s);
            (to_rgba(pm), scale)
        };
        if ctx.opts.ocr && p.needs_ocr() {
            let (img, _) = raster(OCR_SCALE);
            let res = Ocr::get()?.read(&DynamicImage::ImageRgba8(img).to_rgb8(), ctx)?;
            merge_ocr(&mut p, res);
        }
        p.drop_background_images();
        if ctx.opts.images != ImageMode::Placeholder && !p.images.is_empty() {
            let (img, scale) = raster(FIGURE_SCALE);
            for f in &mut p.images {
                let b = &f.bbox;
                let (x, y) = ((b.x0 * scale).max(0.0) as u32, (b.y0 * scale).max(0.0) as u32);
                let w = ((b.width() * scale).round() as u32).min(img.width().saturating_sub(x));
                let h = ((b.height() * scale).round() as u32).min(img.height().saturating_sub(y));
                if w > 0 && h > 0 {
                    let cut = image::imageops::crop_imm(&img, x, y, w, h).to_image();
                    f.png = encode_png(&DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(cut).to_rgb8()));
                }
            }
        }
        parsed.push(p);
    }
    layout::build(&mut doc, parsed, ctx.opts.tables);
    Ok(doc)
}

/// Una imagen suelta es una página escaneada.
pub fn read_image(bytes: &[u8], ctx: &Ctx) -> Result<Doc, Error> {
    let mut frames = Vec::new();
    if matches!(image::guess_format(bytes), Ok(image::ImageFormat::Tiff)) {
        frames = tiff_pages(bytes);
    }
    if frames.is_empty() {
        frames.push(image::load_from_memory(bytes).map_err(crate::corrupt)?.to_rgb8());
    }
    let total = frames.len();
    let mut doc = Doc::with_pages(total);
    let mut parsed = Vec::new();
    for (i, img) in frames.iter().enumerate() {
        ctx.page(i + 1, total)?;
        let mut p = Page::blank(img.width() as f32, img.height() as f32);
        if ctx.opts.ocr {
            let res = Ocr::get()?.read(img, ctx)?;
            // Coordenadas en una página de alto normalizado, como un A4.
            let k = 842.0 / res.height.max(1.0);
            p = Page::blank(res.width * k, 842.0);
            merge_ocr(&mut p, res);
        }
        parsed.push(p);
    }
    layout::build(&mut doc, parsed, ctx.opts.tables);
    // Una foto o un dibujo, no un documento: se conserva la propia imagen.
    if doc.to_markdown().chars().filter(|c| c.is_alphanumeric()).count() < 10 {
        doc.blocks.clear();
        let m = doc.image(bytes.to_vec(), "");
        doc.para(m);
    }
    Ok(doc)
}

fn tiff_pages(bytes: &[u8]) -> Vec<RgbImage> {
    use image::codecs::tiff::TiffDecoder;
    // `image` solo expone la primera página: las demás se leen moviendo el
    // desplazamiento inicial del TIFF a cada directorio.
    let mut out = Vec::new();
    for off in tiff_directories(bytes) {
        let mut b = bytes.to_vec();
        let le = b[0] == b'I';
        b[4..8].copy_from_slice(&if le { off.to_le_bytes() } else { off.to_be_bytes() });
        let Ok(d) = TiffDecoder::new(std::io::Cursor::new(b)) else { continue };
        if let Ok(img) = DynamicImage::from_decoder(d) {
            out.push(img.to_rgb8());
        }
    }
    out
}

fn tiff_directories(b: &[u8]) -> Vec<u32> {
    let le = b.first() == Some(&b'I');
    let u16_at = |i: usize| b.get(i..i + 2).map(|s| if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) });
    let u32_at = |i: usize| {
        b.get(i..i + 4).map(|s| {
            let s = [s[0], s[1], s[2], s[3]];
            if le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) }
        })
    };
    let mut out = Vec::new();
    // BigTIFF (versión 43) no se recorre: se lee solo su primera página.
    if u16_at(2) != Some(42) {
        return out;
    }
    let mut next = u32_at(4).unwrap_or(0);
    while next != 0 && !out.contains(&next) && out.len() < 1000 {
        let Some(n) = u16_at(next as usize) else { break };
        out.push(next);
        next = u32_at(next as usize + 2 + n as usize * 12).unwrap_or(0);
    }
    out
}

/// Añade el texto reconocido que no pise texto digital ya presente.
fn merge_ocr(p: &mut Page, res: OcrPage) {
    if res.width > 0.0 && (res.width > res.height) != (p.width > p.height) {
        // El OCR enderezó la página.
        std::mem::swap(&mut p.width, &mut p.height);
        p.words.clear();
        p.rules.clear();
        p.images.clear();
    }
    let k = p.width / res.width.max(1.0);
    let digital: Vec<Bbox> = p.words.iter().map(|w| w.bbox).collect();
    for line in res.lines {
        let words: Vec<Word> = line
            .into_iter()
            .map(|w| {
                let b = Bbox { x0: w.x0 * k, y0: w.y0 * k, x1: w.x1 * k, y1: w.y1 * k };
                // La caja del detector incluye margen alrededor de la letra.
                Word::scanned(w.text, b)
            })
            .collect();
        if words.iter().any(|w| digital.iter().any(|d| d.overlap(&w.bbox) > 0.3)) {
            continue;
        }
        p.words.extend(words);
    }
    p.scanned = true;
}

fn to_rgba(pm: hayro::vello_cpu::Pixmap) -> RgbaImage {
    let (w, h) = (pm.width() as u32, pm.height() as u32);
    let data = pm.data().iter().flat_map(|p| [p.r, p.g, p.b, p.a]).collect();
    RgbaImage::from_raw(w, h, data).unwrap_or_default()
}

/// Acceso a las páginas de un PDF como imágenes, para mostrarlo en pantalla.
pub struct PdfPreview(Pdf);

impl PdfPreview {
    pub fn open(path: &std::path::Path) -> Result<Self, Error> {
        open(std::fs::read(path)?).map(PdfPreview)
    }

    /// Tamaño en puntos de cada página.
    pub fn sizes(&self) -> Vec<(f32, f32)> {
        self.0.pages().iter().map(|p| p.render_dimensions()).collect()
    }

    pub fn render(&self, page: usize, scale: f32) -> Option<RgbaImage> {
        let p = self.0.pages().get(page)?;
        let (w, h) = p.render_dimensions();
        let scale = scale.min(6000.0 / w.max(h).max(1.0));
        let s = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
        // Un PDF raro no debe tumbar a quien solo quiere verlo.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            to_rgba(render(p, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &s))
        }))
        .ok()
    }
}
