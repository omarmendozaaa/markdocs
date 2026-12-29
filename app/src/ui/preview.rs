use super::Actions;
use crate::app::{Action, App};
use crate::model::Status;
use crate::picture::Picture;
use crate::preview::{Original, Output, Preview};
use crate::theme::{Weight, pal};
use crate::util;
use crate::widgets::{Btn, Icon, badge, chip, column, icon_btn, line, row, row_end, segmented, within, wrapped};
use eframe::egui::{self, Align, Key, Layout, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

pub fn show(app: &mut App, ui: &mut Ui, act: &mut Actions) {
    let App { preview, lib, .. } = app;
    let Some(pre) = preview else { return };
    let Some(f) = lib.file(&pre.id) else { return };
    pre.poll();
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        act.push(Action::ClosePreview);
    }
    let p = pal(ui);
    let full = ui.max_rect();
    let bar = full.with_max_y(full.top() + 68.0);
    ui.painter().rect_filled(bar, 0, p.surface);
    ui.painter().hline(bar.x_range(), bar.bottom(), Stroke::new(1.0, p.border));
    let folder = lib.folder(&f.folder_id).map_or("", |x| &x.name);
    let crumb = format!("{folder}  ›  {}", f.name);
    let mut stats = vec![f.duration_ms.map_or("Convertido".into(), |ms| format!("Convertido en {}", util::duration(ms)))];
    stats.extend(f.pages.filter(|n| *n > 0).map(|n| util::plural(n, "pág.", "págs.")));
    stats.extend(f.tables.filter(|n| *n > 0).map(|n| util::plural(n, "tabla", "tablas")));
    let status = match f.status {
        Status::Queued | Status::Converting => (Status::Converting, None, "Reconvirtiendo…".into()),
        Status::Error => (Status::Error, Some(Icon::Alert), "No se pudo reconvertir".into()),
        _ => (Status::Done, Some(Icon::Check), stats.join(" · ")),
    };
    header(pre, ui, bar.shrink2(vec2(24.0, 0.0)), &crumb, status, act);

    let body = Rect::from_min_max(pos2(full.left() + 24.0, bar.bottom() + 16.0), full.max - vec2(24.0, 20.0));
    let half = (body.width() - 20.0) / 2.0;
    let left = body.with_max_x(body.left() + half);
    let right = body.with_min_x(body.right() - half);
    within(ui, left, "original", column(), |ui| {
        let inner = pane(ui, "Original", &f.path.display().to_string(), |ui| {
            if ui.add(Btn::new("Abrir original").link()).clicked() {
                act.push(Action::OpenPath(f.path.clone()));
            }
        });
        ui.painter().rect_filled(inner, 11, p.muted);
        within(ui, inner, "hoja", column(), |ui| original(ui, &mut pre.original, &f.name, &f.ext));
    });
    within(ui, right, "markdown", column(), |ui| {
        let foot = match &pre.output {
            Output::Ready(d) => format!("{} · UTF-8 · {}", util::plural(d.words, "palabra", "palabras"), pre.path.display()),
            _ => String::new(),
        };
        let mut code = pre.code;
        let inner = pane(ui, "Markdown", &foot, |ui| {
            if let Some(v) = segmented(ui, 220.0, code, &[(false, "Renderizado", ""), (true, "Código", "")]) {
                code = v;
            }
        });
        pre.code = code;
        ui.painter().rect_filled(inner, 11, p.surface);
        within(ui, inner, "texto", column(), |ui| match &mut pre.output {
            Output::Ready(d) => {
                let view = if code { &mut d.source } else { &mut d.rendered };
                // Cada modo recuerda su propia posición.
                let url = ui.push_id(code, |ui| view.ui(ui)).inner;
                if let Some(u) = url {
                    std::thread::spawn(move || opener::open(u));
                }
            }
            Output::Loading(_) => message(ui, "Cargando…"),
            Output::Missing => message(
                ui,
                "No se encontró el archivo .md. Puede que se haya movido o eliminado; usa «Reconvertir» para generarlo de nuevo.",
            ),
        });
    });
}

fn header(pre: &mut Preview, ui: &mut Ui, rect: Rect, crumb: &str, status: (Status, Option<Icon>, String), act: &mut Actions) {
    let p = pal(ui);
    let back = Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(36.0, 36.0));
    ui.painter().rect(back, 8, p.surface, Stroke::new(1.0, p.border_strong), StrokeKind::Inside);
    within(ui, back.shrink(4.0), "volver", row(), |ui| {
        if icon_btn(ui, Icon::Back, "Volver", 16.0, p.text).on_hover_text("Volver (Esc)").clicked() {
            act.push(Action::ClosePreview);
        }
    });
    let ready = matches!(pre.output, Output::Ready(_));
    let now = ui.input(|i| i.time);
    let mut end = rect.right();
    within(ui, rect, "acciones", row_end(), |ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let copied = pre.copied.is_some_and(|t| now - t < 1.6);
        let (icon, label) = if copied { (Icon::Check, "Copiado") } else { (Icon::Copy, "Copiar Markdown") };
        if ui.add_enabled(ready, Btn::new(label).icon(icon).primary().width(174.0)).clicked()
            && let Output::Ready(d) = &pre.output
        {
            ui.ctx().copy_text(d.markdown.clone());
            pre.copied = Some(now);
            ui.ctx().request_repaint_after_secs(1.7);
        }
        if ui.add_enabled(status.0 != Status::Converting, Btn::new("Reconvertir")).clicked() {
            act.push(Action::Convert(vec![pre.id.clone()]));
        }
        if ui.add_enabled(ready, Btn::new("Mostrar en carpeta")).clicked() {
            act.push(Action::Reveal(pre.path.clone()));
        }
        chip(ui, status.0, status.1, &status.2);
        end = ui.min_rect().left() - 12.0;
    });
    let words = Rect::from_min_max(pos2(back.right() + 12.0, rect.center().y - 20.0), pos2(end, rect.center().y + 22.0));
    within(ui, words, "titulos", column(), |ui| {
        line(ui, crumb, 12.0, Weight::Regular, p.text_2);
        ui.add_space(3.0);
        let name = pre.path.file_name().unwrap_or_default().to_string_lossy();
        line(ui, &name, 18.0, Weight::Semibold, p.text);
    });
}

/// Encabezado, pie y marco de una mitad. Devuelve el interior del marco.
fn pane(ui: &mut Ui, title: &str, foot: &str, tools: impl FnOnce(&mut Ui)) -> Rect {
    let p = pal(ui);
    let r = ui.max_rect();
    let head = r.with_max_y(r.top() + 38.0);
    within(ui, head, "titulo", row(), |ui| line(ui, title, 13.0, Weight::Semibold, p.text_3));
    within(ui, head, "herramientas", row_end(), tools);
    let foot_rect = r.with_min_y(r.bottom() - 18.0);
    within(ui, foot_rect, "pie", row(), |ui| line(ui, foot, 12.0, Weight::Regular, p.text_2));
    let body = Rect::from_min_max(pos2(r.left(), head.bottom() + 8.0), pos2(r.right(), foot_rect.top() - 8.0));
    ui.painter().rect_stroke(body, 12, Stroke::new(1.0, p.border), StrokeKind::Inside);
    body.shrink(1.0)
}

fn message(ui: &mut Ui, s: &str) {
    let area = ui.available_rect_before_wrap();
    within(ui, area.shrink2(vec2(20.0, 40.0)), "mensaje", Layout::top_down(Align::Center), |ui| wrapped(ui, s, 13.0, pal(ui).text_2));
}

fn original(ui: &mut Ui, original: &mut Original, name: &str, ext: &str) {
    match original {
        Original::Pdf(pages) if !pages.failed() => pages.ui(ui),
        Original::Image(pic) if !matches!(pic, Picture::Failed) => {
            if let Picture::Ready(tex, size) = pic.poll(ui.ctx()) {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    let w = ui.available_width() - 40.0;
                    let k = (w / size.x).min(1.0);
                    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y * k + 40.0), Sense::hover());
                    let r = Rect::from_center_size(area.center(), *size * k);
                    let uv = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
                    ui.painter().rect_filled(r, 0, egui::Color32::WHITE);
                    ui.painter().image(tex.id(), r, uv, egui::Color32::WHITE);
                });
            }
        }
        _ => {
            let p = pal(ui);
            let c = ui.available_rect_before_wrap().center();
            within(ui, Rect::from_center_size(c, vec2(320.0, 150.0)), "sin-vista", Layout::top_down(Align::Center), |ui| {
                badge(ui, ext, vec2(64.0, 44.0));
                ui.add_space(12.0);
                line(ui, name, 14.0, Weight::Semibold, p.text);
                ui.add_space(10.0);
                wrapped(ui, "Este documento no se puede previsualizar aquí. Ábrelo con su aplicación para compararlo.", 13.0, p.text_2);
            });
        }
    }
}
