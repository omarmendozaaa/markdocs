//! Visor del PDF original: las páginas se pintan bajo demanda en otro hilo.

use crate::theme::{Weight, font, pal};
use crate::widgets::{Icon, icon_btn, within};
use eframe::egui::{
    self, Align2, Color32, ColorImage, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2,
    vec2,
};
use markdocs_engine::PdfPreview;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex};

const GAP: f32 = 16.0;

enum Event {
    Sizes(Vec<(f32, f32)>),
    Page(usize, u32, Option<ColorImage>),
    Failed,
}

/// Páginas que se ven ahora, con el ancho en píxeles que necesitan.
#[derive(Default)]
struct Wanted {
    pages: Vec<(usize, u32)>,
    closed: bool,
}

pub struct Pages {
    sizes: Vec<(f32, f32)>,
    failed: bool,
    shown: HashMap<usize, (u32, Option<TextureHandle>)>,
    events: Receiver<Event>,
    wanted: Arc<(Mutex<Wanted>, Condvar)>,
    zoom: f32,
}

impl Drop for Pages {
    fn drop(&mut self) {
        if let Ok(mut w) = self.wanted.0.lock() {
            w.closed = true;
        }
        self.wanted.1.notify_all();
    }
}

impl Pages {
    pub fn open(ctx: &egui::Context, path: PathBuf) -> Pages {
        let (tx, events) = channel();
        let wanted: Arc<(Mutex<Wanted>, Condvar)> = Arc::default();
        let (ctx, queue) = (ctx.clone(), wanted.clone());
        let work = move || {
            let send = |e| {
                let ok = tx.send(e).is_ok();
                ctx.request_repaint();
                ok
            };
            let Ok(doc) = PdfPreview::open(&path) else {
                send(Event::Failed);
                return;
            };
            let sizes = doc.sizes();
            send(Event::Sizes(sizes.clone()));
            loop {
                let Ok(mut w) = queue.0.lock() else { return };
                while w.pages.is_empty() && !w.closed {
                    match queue.1.wait(w) {
                        Ok(next) => w = next,
                        Err(_) => return,
                    }
                }
                if w.closed {
                    return;
                }
                let (page, width) = w.pages.remove(0);
                drop(w);
                let scale = width as f32 / sizes[page].0.max(1.0);
                let img = doc.render(page, scale).map(|i| crate::picture::color_image(&i));
                if !send(Event::Page(page, width, img)) {
                    return;
                }
            }
        };
        // Un PDF muy anidado necesita más pila que la habitual.
        let _ = std::thread::Builder::new().stack_size(64 << 20).spawn(work);
        Pages { sizes: Vec::new(), failed: false, shown: HashMap::new(), events, wanted, zoom: 1.0 }
    }

    pub fn failed(&self) -> bool {
        self.failed
    }

    pub fn ui(&mut self, ui: &mut Ui) {
        while let Ok(e) = self.events.try_recv() {
            match e {
                Event::Sizes(s) => self.sizes = s,
                Event::Failed => self.failed = true,
                Event::Page(n, width, img) => {
                    let tex = img.map(|i| ui.ctx().load_texture(format!("pagina-{n}"), i, TextureOptions::LINEAR));
                    self.shown.insert(n, (width, tex));
                }
            }
        }
        let p = pal(ui);
        let area = ui.available_rect_before_wrap();
        if ui.rect_contains_pointer(area) {
            // Ctrl/⌘ + rueda, o pellizcar en un panel táctil.
            self.zoom *= ui.input(|i| i.zoom_delta());
        }
        self.zoom = self.zoom.clamp(0.25, 4.0);
        let widest = self.sizes.iter().map(|s| s.0).fold(1.0, f32::max);
        let unit = (area.width() - 2.0 * GAP - 8.0).max(80.0) * self.zoom / widest;
        let total = vec2((widest * unit + 2.0 * GAP).max(area.width()), self.sizes.iter().map(|s| s.1 * unit + GAP).sum::<f32>() + GAP);
        let mut current = 0;
        ScrollArea::both().id_salt("paginas").auto_shrink(false).show_viewport(ui, |ui, view| {
            let origin = ui.min_rect().min;
            ui.allocate_exact_size(total, Sense::hover());
            let mut wanted = Vec::new();
            let mut y = GAP;
            for (n, &(w, h)) in self.sizes.iter().enumerate() {
                let size = vec2(w, h) * unit;
                let rect = Rect::from_min_size(origin + vec2((total.x - size.x) / 2.0, y), size);
                if y < view.center().y {
                    current = n;
                }
                let near = y < view.bottom() + view.height() * 0.5 && y + size.y > view.top() - view.height() * 0.5;
                y += size.y + GAP;
                if !near {
                    // Lejos de la vista: se libera su textura.
                    self.shown.remove(&n);
                    continue;
                }
                let px = (size.x * ui.ctx().pixels_per_point()).round() as u32;
                ui.painter().rect_filled(rect, 0, Color32::WHITE);
                let ready = self.shown.get(&n);
                if let Some((_, Some(tex))) = ready {
                    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), rect, uv, Color32::WHITE);
                }
                ui.painter().rect_stroke(rect, 0, Stroke::new(1.0, p.border_strong), StrokeKind::Outside);
                if ready.is_none_or(|(width, _)| *width != px) {
                    wanted.push((n, px));
                }
            }
            if let Ok(mut w) = self.wanted.0.lock() {
                w.pages = wanted;
            }
            self.wanted.1.notify_one();
        });
        if !self.sizes.is_empty() {
            self.toolbar(ui, area, current);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, area: Rect, current: usize) {
        let p = pal(ui);
        let size = Vec2::new(212.0, 36.0);
        let rect = Rect::from_min_size(pos2(area.center().x - size.x / 2.0, area.bottom() - size.y - 14.0), size);
        ui.painter().rect(rect, 18, p.surface, Stroke::new(1.0, p.border_strong), StrokeKind::Inside);
        within(ui, rect.shrink2(vec2(10.0, 4.0)), "pdf-barra", crate::widgets::row(), |ui| {
            if icon_btn(ui, Icon::Minus, "Alejar", 14.0, p.text).clicked() {
                self.zoom /= 1.25;
            }
            let (r, zoom) = ui.allocate_exact_size(vec2(44.0, 28.0), Sense::click());
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                format!("{:.0} %", self.zoom * 100.0),
                font(12.0, Weight::Regular),
                p.text_2,
            );
            if zoom.on_hover_text("Ajustar al ancho").clicked() {
                self.zoom = 1.0;
            }
            if icon_btn(ui, Icon::Plus, "Acercar", 14.0, p.text).clicked() {
                self.zoom *= 1.25;
            }
            let at = pos2(rect.right() - 16.0, rect.center().y);
            ui.painter().text(
                at,
                Align2::RIGHT_CENTER,
                format!("{} / {}", current + 1, self.sizes.len()),
                font(12.0, Weight::Regular),
                p.text_2,
            );
        });
    }
}
