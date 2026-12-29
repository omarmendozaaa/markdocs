//! Interfaz. Cada función dibuja una zona y añade acciones a la lista.

mod dialogs;
mod panel;
mod preview;
mod sidebar;
mod welcome;
mod workspace;

use crate::app::{Action, App};
use crate::theme::{Weight, font, pal};
use crate::widgets::dashed;
use eframe::egui::{self, Align2, CentralPanel, Frame, Id, LayerId, Margin, Order, Panel, Stroke, Ui};

pub type Actions = Vec<Action>;

pub fn root(app: &mut App, ui: &mut Ui) -> Actions {
    let mut act = Vec::new();
    let p = pal(ui);
    let narrow = ui.available_width() < 1240.0;
    let base = Frame::new().fill(p.bg);
    if app.preview.is_some() {
        CentralPanel::default().frame(base).show(ui, |ui| preview::show(app, ui, &mut act));
    } else if app.lib.data.folders.is_empty() {
        CentralPanel::default().frame(base).show(ui, |ui| welcome::show(ui, &mut act));
    } else {
        let side = Frame::new().fill(p.chrome).inner_margin(Margin::symmetric(12, 16));
        Panel::left("sidebar")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(if narrow { 220.0 } else { 264.0 })
            .frame(side)
            .show(ui, |ui| sidebar::show(app, ui, &mut act));
        let pad = if narrow { 16 } else { 20 };
        let right = Frame::new().fill(p.surface);
        Panel::right("panel")
            .resizable(false)
            .show_separator_line(false)
            .exact_size(if narrow { 280.0 } else { 336.0 })
            .frame(right)
            .show(ui, |ui| panel::show(app, ui, pad, &mut act));
        let x = if narrow { 18 } else { 28 };
        CentralPanel::default().frame(base).show(ui, |ui| workspace::show(app, ui, narrow, x, &mut act));
    }
    dialogs::show(app, ui, &mut act);
    if ui.input(|i| !i.raw.hovered_files.is_empty()) {
        veil(ui);
    }
    act
}

/// Línea que separa un panel lateral del contenido.
fn edge(ui: &Ui, right: bool) {
    let r = ui.clip_rect();
    let x = if right { r.right() - 0.5 } else { r.left() + 0.5 };
    ui.painter().vline(x, r.y_range(), Stroke::new(1.0, pal(ui).border));
}

fn veil(ui: &mut Ui) {
    let p = pal(ui);
    let rect = ui.ctx().content_rect();
    let layer = LayerId::new(Order::Foreground, Id::unique("soltar"));
    ui.scope_builder(egui::UiBuilder::new().layer_id(layer).max_rect(rect), |ui| {
        ui.set_clip_rect(rect);
        dashed(ui, rect.shrink(6.0), 12.0, p.accent_soft.gamma_multiply(0.92), Stroke::new(3.0, p.drop));
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Suelta para agregar a Markdocs",
            font(20.0, Weight::Semibold),
            p.accent_text,
        );
    });
}
