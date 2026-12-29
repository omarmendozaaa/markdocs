//! Documento abierto: original a un lado y Markdown al otro.

use crate::mdview::MdView;
use crate::model::LibFile;
use crate::pages::Pages;
use crate::picture::{Picture, Source};
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

pub struct Doc {
    pub markdown: String,
    pub words: usize,
    pub rendered: MdView,
    pub source: MdView,
}

pub enum Output {
    Loading(Receiver<Option<Box<Doc>>>),
    Ready(Box<Doc>),
    Missing,
}

pub enum Original {
    Pdf(Pages),
    Image(Picture),
    None,
}

pub struct Preview {
    pub id: String,
    pub converted_at: Option<i64>,
    pub path: PathBuf,
    pub output: Output,
    pub original: Original,
    pub code: bool,
    pub copied: Option<f64>,
}

impl Preview {
    pub fn open(ctx: &egui::Context, f: &LibFile) -> Preview {
        let original = match f.ext.as_str() {
            "pdf" => Original::Pdf(Pages::open(ctx, f.path.clone())),
            "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff" => Original::Image(Picture::load(ctx, Source::File(f.path.clone()))),
            _ => Original::None,
        };
        let mut p = Preview {
            id: f.id.clone(),
            converted_at: None,
            path: PathBuf::new(),
            output: Output::Missing,
            original,
            code: false,
            copied: None,
        };
        p.reload(ctx, f);
        p
    }

    pub fn reload(&mut self, ctx: &egui::Context, f: &LibFile) {
        self.converted_at = f.converted_at;
        self.path = f.output_path.clone().unwrap_or_default();
        let (tx, rx) = channel();
        let (path, ctx) = (self.path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let doc = std::fs::read(&path).ok().map(|raw| {
                let markdown = String::from_utf8_lossy(&raw).into_owned();
                let base = path.parent().map(PathBuf::from).unwrap_or_default();
                Box::new(Doc {
                    words: markdown.split_whitespace().count(),
                    rendered: MdView::rendered(&markdown, &base),
                    source: MdView::source(&markdown),
                    markdown,
                })
            });
            let _ = tx.send(doc);
            ctx.request_repaint();
        });
        self.output = Output::Loading(rx);
    }

    pub fn poll(&mut self) {
        if let Output::Loading(rx) = &self.output
            && let Ok(doc) = rx.try_recv()
        {
            self.output = doc.map_or(Output::Missing, Output::Ready);
        }
    }
}
