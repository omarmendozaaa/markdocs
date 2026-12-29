//! Carga de imágenes en segundo plano.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, Vec2, vec2};
use image::{DynamicImage, ImageDecoder, ImageReader};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

const MAX_SIDE: u32 = 2048;

#[derive(Clone)]
pub enum Source {
    File(PathBuf),
    /// Contenido en base64 de una URL `data:`.
    Base64(std::sync::Arc<str>),
}

pub enum Picture {
    Loading(Receiver<Option<ColorImage>>),
    Ready(TextureHandle, Vec2),
    Failed,
}

impl Picture {
    pub fn load(ctx: &egui::Context, source: Source) -> Picture {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(decode(source));
            ctx.request_repaint();
        });
        Picture::Loading(rx)
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> &Picture {
        if let Picture::Loading(rx) = self
            && let Ok(done) = rx.try_recv()
        {
            *self = match done {
                Some(img) => {
                    let size = vec2(img.width() as f32, img.height() as f32);
                    Picture::Ready(ctx.load_texture("imagen", img, TextureOptions::LINEAR), size)
                }
                None => Picture::Failed,
            };
        }
        self
    }
}

fn decode(source: Source) -> Option<ColorImage> {
    let bytes = match source {
        Source::File(p) => std::fs::read(p).ok()?,
        Source::Base64(b) => {
            use base64::Engine;
            let clean: String = b.split_whitespace().collect();
            base64::engine::general_purpose::STANDARD.decode(clean).ok()?
        }
    };
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    if img.width().max(img.height()) > MAX_SIDE {
        img = img.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    Some(color_image(&img.to_rgba8()))
}

pub fn color_image(img: &image::RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}
