//! OCR con los modelos PP-OCRv6 (los mismos que usa Docling a través de
//! RapidOCR), ejecutados con `rten`. Los modelos van dentro del binario.

use crate::{Ctx, Error};
use image::imageops::{self, FilterType};
use image::{Rgb, RgbImage};
use rten::Model;
use rten_tensor::prelude::*;
use rten_tensor::{NdTensor, NdTensorView};
use std::sync::OnceLock;

/// Lado mayor de la imagen para detectar texto; el reconocimiento usa la original.
const DET_MAX: f32 = 1600.0;
const DET_MIN: f32 = 736.0;
const REC_H: u32 = 48;
const BATCH: usize = 6;

pub struct Ocr {
    det: Model,
    rec: Model,
    cls: Model,
    chars: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct OcrWord {
    pub text: String,
    pub x0: f32,
    pub x1: f32,
    pub y0: f32,
    pub y1: f32,
}

pub struct OcrPage {
    pub width: f32,
    pub height: f32,
    /// Líneas detectadas, cada una con sus palabras, en píxeles de la página
    /// ya enderezada.
    pub lines: Vec<Vec<OcrWord>>,
}

/// Rectángulo orientado: centro, dirección del texto y semiejes.
#[derive(Clone, Copy, Debug)]
struct Quad {
    c: [f32; 2],
    u: [f32; 2],
    hw: f32,
    hh: f32,
}

fn internal(e: impl std::fmt::Display) -> Error {
    Error::Internal(format!("OCR: {e}"))
}

impl Ocr {
    pub fn get() -> Result<&'static Ocr, Error> {
        static OCR: OnceLock<Result<Ocr, String>> = OnceLock::new();
        OCR.get_or_init(|| Ocr::load().map_err(|e| e.to_string())).as_ref().map_err(internal)
    }

    fn load() -> Result<Ocr, rten::LoadError> {
        let rec = Model::load_static_slice(include_bytes!("../models/rec.onnx"))?;
        let mut chars = vec![String::new()];
        chars.extend(rec.metadata().get("character").unwrap_or("").split('\n').map(Into::into));
        // El modelo reserva la última clase para el espacio.
        if chars.last().is_some_and(String::is_empty) {
            chars.pop();
        }
        chars.push(" ".into());
        Ok(Ocr {
            det: Model::load_static_slice(include_bytes!("../models/det.onnx"))?,
            cls: Model::load_static_slice(include_bytes!("../models/cls.onnx"))?,
            rec,
            chars,
        })
    }

    pub fn read(&self, img: &RgbImage, ctx: &Ctx) -> Result<OcrPage, Error> {
        let mut page = std::borrow::Cow::Borrowed(img);
        let mut quads = self.detect(&page)?;
        ctx.check()?;
        // Página escaneada de lado: la mayoría de las líneas son verticales.
        let tall = quads.iter().filter(|q| q.hh > q.hw * 1.5).count();
        if quads.len() >= 3 && tall * 2 > quads.len() {
            page = std::borrow::Cow::Owned(imageops::rotate90(&*page));
            quads = self.detect(&page)?;
        }
        if self.upside_down(&page, &quads)? {
            page = std::borrow::Cow::Owned(imageops::rotate180(&*page));
            quads = self.detect(&page)?;
        }
        let lines = self.recognise(&page, &quads, ctx)?;
        Ok(OcrPage { width: page.width() as f32, height: page.height() as f32, lines })
    }

    fn detect(&self, img: &RgbImage) -> Result<Vec<Quad>, Error> {
        let (w, h) = (img.width() as f32, img.height() as f32);
        if w < 4.0 || h < 4.0 {
            return Ok(Vec::new());
        }
        let scale = (DET_MIN / w.min(h)).max(1.0).min(DET_MAX / w.max(h));
        let round = |v: f32| ((v * scale / 32.0).round().max(1.0) * 32.0) as u32;
        let (rw, rh) = (round(w), round(h));
        let small = imageops::resize(img, rw, rh, FilterType::Triangle);
        let mut input = NdTensor::zeros([1, 3, rh as usize, rw as usize]);
        for (x, y, p) in small.enumerate_pixels() {
            for c in 0..3 {
                input[[0, c, y as usize, x as usize]] = p.0[c] as f32 / 127.5 - 1.0;
            }
        }
        let out = self.det.run_one(input.view().into(), None).map_err(internal)?;
        let prob: NdTensor<f32, 4> = out.try_into().map_err(internal)?;
        let prob = prob.to_vec();
        let (sx, sy) = (w / rw as f32, h / rh as f32);
        Ok(components(&prob, rw as usize, rh as usize)
            .into_iter()
            .map(|mut q| {
                // Escalas casi iguales: basta con ajustar centro y semiejes.
                q.c = [q.c[0] * sx, q.c[1] * sy];
                q.hw *= sx;
                q.hh *= sy;
                q
            })
            .filter(|q| q.hw * 2.0 > 3.0 && q.hh * 2.0 > 3.0)
            .collect())
    }

    fn upside_down(&self, img: &RgbImage, quads: &[Quad]) -> Result<bool, Error> {
        let mut wide: Vec<&Quad> = quads.iter().filter(|q| q.hw > q.hh * 2.0).collect();
        wide.sort_by(|a, b| b.hw.total_cmp(&a.hw));
        wide.truncate(9);
        if wide.len() < 3 {
            return Ok(false);
        }
        let crops: Vec<RgbImage> = wide.iter().map(|q| crop(img, q, Some(192))).collect();
        let input = batch(&crops, 192);
        let out: NdTensor<f32, 2> = self.cls.run_one(input.view().into(), None).map_err(internal)?.try_into().map_err(internal)?;
        let flipped = (0..crops.len()).filter(|i| out[[*i, 1]] > 0.9).count();
        Ok(flipped * 2 > crops.len())
    }

    fn recognise(&self, img: &RgbImage, quads: &[Quad], ctx: &Ctx) -> Result<Vec<Vec<OcrWord>>, Error> {
        // Inclinación del escaneo: la mediana de las líneas largas. Las
        // posiciones se enderezan para que filas y columnas queden alineadas.
        let mut angles: Vec<f32> = quads.iter().filter(|q| q.hw > q.hh * 4.0).map(|q| q.u[1].atan2(q.u[0])).collect();
        angles.sort_by(f32::total_cmp);
        let (sin, cos) = angles.get(angles.len() / 2).copied().unwrap_or(0.0).sin_cos();
        let (mx, my) = (img.width() as f32 / 2.0, img.height() as f32 / 2.0);
        let level = |q: &Quad| {
            let (dx, dy) = (q.c[0] - mx, q.c[1] - my);
            Quad { c: [mx + dx * cos + dy * sin, my - dx * sin + dy * cos], ..*q }
        };
        let mut order: Vec<usize> = (0..quads.len()).collect();
        order.sort_by(|a, b| (quads[*a].hw / quads[*a].hh).total_cmp(&(quads[*b].hw / quads[*b].hh)));
        let mut lines = vec![Vec::new(); quads.len()];
        for group in order.chunks(BATCH) {
            ctx.check()?;
            let crops: Vec<RgbImage> = group.iter().map(|i| crop(img, &quads[*i], None)).collect();
            let width = crops.iter().map(|c| c.width()).max().unwrap_or(1).max(320);
            let input = batch(&crops, width);
            let out: NdTensor<f32, 3> = self.rec.run_one(input.view().into(), None).map_err(internal)?.try_into().map_err(internal)?;
            for (k, &i) in group.iter().enumerate() {
                let frac = width as f32 / crops[k].width() as f32;
                let (chars, score) = self.decode(out.slice(k), frac);
                if score >= 0.5 {
                    lines[i] = words(&chars, &level(&quads[i]));
                }
            }
        }
        lines.retain(|l| !l.is_empty());
        Ok(lines)
    }

    /// Decodificación CTC voraz: caracteres con su posición relativa (0–1).
    fn decode(&self, probs: NdTensorView<f32, 2>, frac: f32) -> (Vec<(&str, f32)>, f32) {
        let [steps, _] = probs.shape();
        let (mut out, mut total, mut last) = (Vec::new(), 0.0, 0);
        for t in 0..steps {
            let row = probs.slice(t);
            let (best, p) = row.iter().enumerate().fold((0, f32::MIN), |m, (i, p)| if *p > m.1 { (i, *p) } else { m });
            if best != 0
                && best != last
                && let Some(c) = self.chars.get(best)
            {
                out.push((c.as_str(), ((t as f32 + 0.5) / steps as f32 * frac).min(1.0)));
                total += p;
            }
            last = best;
        }
        let score = if out.is_empty() { 0.0 } else { total / out.len() as f32 };
        (out, score)
    }
}

fn words(chars: &[(&str, f32)], q: &Quad) -> Vec<OcrWord> {
    let mut out: Vec<OcrWord> = Vec::new();
    let n = chars.len().max(1) as f32;
    let half = 0.5 / n;
    let left = q.c[0] - q.hw;
    let at = |f: f32| left + f.clamp(0.0, 1.0) * q.hw * 2.0;
    let mut fresh = true;
    // En líneas inclinadas, cada palabra lleva la altura del centro de la línea.
    let (y0, y1) = (q.c[1] - q.hh, q.c[1] + q.hh);
    for (c, pos) in chars {
        if c.trim().is_empty() {
            fresh = true;
            continue;
        }
        if fresh {
            out.push(OcrWord { text: String::new(), x0: at(pos - half), x1: 0.0, y0, y1 });
            fresh = false;
        }
        let w = out.last_mut().unwrap();
        w.text.push_str(c);
        w.x1 = at(pos + half);
    }
    // El modelo no conoce «¡» y lo lee como «i»: «iHola!» → «¡Hola!».
    if out.iter().any(|w| w.text.ends_with('!')) {
        for w in &mut out {
            if let Some(rest) = w.text.strip_prefix('i').filter(|r| r.starts_with(char::is_uppercase)) {
                w.text = format!("¡{rest}");
            }
        }
    }
    out
}

/// Lote normalizado a [-1, 1], relleno con ceros a la derecha.
fn batch(crops: &[RgbImage], width: u32) -> NdTensor<f32, 4> {
    let mut t = NdTensor::zeros([crops.len(), 3, REC_H as usize, width as usize]);
    for (i, img) in crops.iter().enumerate() {
        for (x, y, p) in img.enumerate_pixels() {
            for c in 0..3 {
                t[[i, c, y as usize, x as usize]] = p.0[c] as f32 / 127.5 - 1.0;
            }
        }
    }
    t
}

/// Recorta el rectángulo orientado, enderezado y a 48 px de alto.
fn crop(img: &RgbImage, q: &Quad, max_width: Option<u32>) -> RgbImage {
    let vertical = q.hh > q.hw * 1.5;
    let (w, h) = ((q.hw * 2.0).round().max(1.0) as u32, (q.hh * 2.0).round().max(1.0) as u32);
    let v = [-q.u[1], q.u[0]];
    let mut out = RgbImage::new(w, h);
    for (x, y, p) in out.enumerate_pixels_mut() {
        let (a, b) = (x as f32 + 0.5 - q.hw, y as f32 + 0.5 - q.hh);
        *p = sample(img, q.c[0] + a * q.u[0] + b * v[0] - 0.5, q.c[1] + a * q.u[1] + b * v[1] - 0.5);
    }
    if vertical {
        out = imageops::rotate270(&out);
    }
    let ratio = out.width() as f32 / out.height() as f32;
    let width = ((REC_H as f32 * ratio).ceil() as u32).clamp(1, max_width.unwrap_or(4000));
    imageops::resize(&out, width, REC_H, FilterType::Triangle)
}

fn sample(img: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    let x = x.clamp(0.0, img.width() as f32 - 1.0);
    let y = y.clamp(0.0, img.height() as f32 - 1.0);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(img.width() - 1), (y0 + 1).min(img.height() - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let (a, b, c, d) = (img.get_pixel(x0, y0), img.get_pixel(x1, y0), img.get_pixel(x0, y1), img.get_pixel(x1, y1));
    Rgb(std::array::from_fn(|i| {
        let top = a.0[i] as f32 * (1.0 - fx) + b.0[i] as f32 * fx;
        let bottom = c.0[i] as f32 * (1.0 - fx) + d.0[i] as f32 * fx;
        (top * (1.0 - fy) + bottom * fy).round() as u8
    }))
}

/// Posproceso DB: regiones con texto a rectángulos orientados.
fn components(prob: &[f32], w: usize, h: usize) -> Vec<Quad> {
    // Umbral y dilatación 2×2.
    let on = |x: usize, y: usize| prob[y * w + x] > 0.3;
    let mut mask = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            mask[y * w + x] = on(x, y) || (x > 0 && on(x - 1, y)) || (y > 0 && on(x, y - 1)) || (x > 0 && y > 0 && on(x - 1, y - 1));
        }
    }
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !mask[start] {
            continue;
        }
        mask[start] = false;
        stack.push(start);
        let (mut sum, mut count) = (0.0, 0);
        // Los extremos de cada fila bastan para la envolvente convexa.
        let mut rows: std::collections::BTreeMap<usize, (usize, usize)> = Default::default();
        while let Some(p) = stack.pop() {
            let (x, y) = (p % w, p / w);
            sum += prob[p];
            count += 1;
            let r = rows.entry(y).or_insert((x, x));
            *r = (r.0.min(x), r.1.max(x));
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    if std::mem::take(&mut mask[ny * w + nx]) {
                        stack.push(ny * w + nx);
                    }
                }
            }
        }
        if count < 10 || sum / (count as f32) < 0.45 {
            continue;
        }
        let pts: Vec<[f32; 2]> = rows.iter().flat_map(|(y, (a, b))| [[*a as f32, *y as f32], [*b as f32, *y as f32]]).collect();
        let Some(mut q) = min_rect(&pts) else { continue };
        if q.hw.min(q.hh) * 2.0 < 3.0 {
            continue;
        }
        // DB predice el núcleo del texto: se expande según área y perímetro.
        let d = (4.0 * q.hw * q.hh) * 1.6 / (4.0 * (q.hw + q.hh));
        q.hw += d;
        q.hh += d;
        out.push(q);
    }
    out
}

fn min_rect(pts: &[[f32; 2]]) -> Option<Quad> {
    let hull = hull(pts);
    if hull.len() < 3 {
        return None;
    }
    let mut best: Option<(f32, Quad)> = None;
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        if len < 1e-3 {
            continue;
        }
        let mut u = [dx / len, dy / len];
        // El eje más horizontal es la dirección de lectura.
        if u[0].abs() < u[1].abs() {
            u = [-u[1], u[0]];
        }
        if u[0] < 0.0 {
            u = [-u[0], -u[1]];
        }
        let v = [-u[1], u[0]];
        let range =
            |d: [f32; 2]| hull.iter().map(|p| p[0] * d[0] + p[1] * d[1]).fold((f32::MAX, f32::MIN), |m, x| (m.0.min(x), m.1.max(x)));
        let ((a0, a1), (b0, b1)) = (range(u), range(v));
        let area = (a1 - a0) * (b1 - b0);
        if best.is_none_or(|(m, _)| area < m) {
            let (ca, cb) = ((a0 + a1) / 2.0, (b0 + b1) / 2.0);
            let c = [ca * u[0] + cb * v[0], ca * u[1] + cb * v[1]];
            best = Some((area, Quad { c, u, hw: (a1 - a0) / 2.0, hh: (b1 - b0) / 2.0 }));
        }
    }
    best.map(|b| b.1)
}

fn hull(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut p = pts.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup();
    let half = |it: &mut dyn Iterator<Item = [f32; 2]>| {
        let mut h: Vec<[f32; 2]> = Vec::new();
        for q in it {
            while h.len() >= 2 {
                let (a, b) = (h[h.len() - 2], h[h.len() - 1]);
                if (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]) > 0.0 {
                    break;
                }
                h.pop();
            }
            h.push(q);
        }
        h.pop();
        h
    };
    let mut lower = half(&mut p.iter().copied());
    lower.extend(half(&mut p.iter().rev().copied()));
    lower
}
