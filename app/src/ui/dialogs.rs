use super::Actions;
use super::panel::path_box;
use crate::app::{Action, App, Dialog};
use crate::model::Theme;
use crate::theme::{Weight, font, pal, text};
use crate::widgets::{Btn, line, row_end, segmented, wrapped};
use eframe::egui::{self, Frame, Id, Key, Margin, Modal, Stroke, TextEdit, Ui, vec2};

pub fn show(app: &mut App, ui: &mut Ui, act: &mut Actions) {
    let p = pal(ui);
    let Some(dialog) = &mut app.dialog else { return };
    let wide = matches!(dialog, Dialog::Settings);
    let frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12)
        .inner_margin(Margin::same(24))
        .shadow(egui::Shadow { offset: [0, 16], blur: 48, spread: 0, color: egui::Color32::from_black_alpha(70) });
    let modal = Modal::new(Id::unique("dialogo"))
        .backdrop_color(egui::Color32::from_black_alpha(if ui.visuals().dark_mode { 140 } else { 80 }))
        .frame(frame);
    let shown = modal.show(ui.ctx(), |ui| {
        ui.set_width(if wide { 510.0 } else { 390.0 });
        match dialog {
            Dialog::New(name) => name_form(ui, "Nueva carpeta", "Crear carpeta", name, act, Action::CreateFolder),
            Dialog::Rename(id, name) => {
                let id = id.clone();
                name_form(ui, "Cambiar nombre", "Guardar", name, act, |n| Action::RenameFolder(id, n));
            }
            Dialog::Delete(id) => {
                let name = app.lib.folder(id).map_or("", |f| &f.name);
                line(ui, &format!("¿Quitar «{name}»?"), 18.0, Weight::Semibold, p.text);
                ui.add_space(14.0);
                wrapped(ui, "La carpeta y su lista de archivos se quitan de Markdocs. Los documentos originales y los .md ya generados permanecen en el disco.", 13.0, p.text_3);
                ui.add_space(18.0);
                footer(ui, |ui| {
                    if ui.add(Btn::new("Quitar carpeta").danger().height(40.0)).clicked() {
                        act.push(Action::DeleteFolder(id.clone()));
                    }
                    cancel(ui, act);
                });
            }
            Dialog::Settings => {
                line(ui, "Ajustes", 18.0, Weight::Semibold, p.text);
                let s = &app.lib.data.settings;
                field(ui, "Tema");
                let w = ui.available_width();
                if let Some(t) = segmented(ui, w, s.theme, &[(Theme::System, "Sistema", ""), (Theme::Light, "Claro", ""), (Theme::Dark, "Oscuro", "")]) {
                    act.push(Action::Theme(t));
                }
                field(ui, "Carpeta de salida para carpetas nuevas");
                if path_box(ui, &s.output_root.display().to_string(), true) {
                    act.push(Action::PickOutputRoot);
                }
                if let Some(dir) = &app.old_engine {
                    field(ui, "Motor de la versión anterior");
                    wrapped(ui, &format!("Markdocs ya no usa Python. Sigue ocupando espacio en {}", dir.display()), 13.0, p.text_2);
                    ui.add_space(8.0);
                    let label = if app.removing_engine { "Eliminando…" } else { "Eliminar motor antiguo" };
                    if ui.add_enabled(!app.removing_engine, Btn::new(label).small()).clicked() {
                        act.push(Action::RemoveOldEngine);
                    }
                }
                ui.add_space(20.0);
                footer(ui, |ui| {
                    if ui.add(Btn::new("Listo").primary()).clicked() {
                        act.push(Action::CloseDialog);
                    }
                    let version = concat!("Markdocs ", env!("CARGO_PKG_VERSION"), " · motor ");
                    ui.with_layout(crate::widgets::row(), |ui| line(ui, &format!("{version}{}", markdocs_engine::VERSION), 12.0, Weight::Regular, p.text_2));
                });
            }
        }
    });
    if shown.should_close() {
        act.push(Action::CloseDialog);
    }
}

fn field(ui: &mut Ui, label: &str) {
    ui.add_space(18.0);
    line(ui, label, 13.0, Weight::Regular, pal(ui).text_3);
    ui.add_space(6.0);
}

fn footer(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), row_end(), add);
}

fn cancel(ui: &mut Ui, act: &mut Actions) {
    if ui.add(Btn::new("Cancelar").height(40.0)).clicked() {
        act.push(Action::CloseDialog);
    }
}

fn name_form(ui: &mut Ui, title: &str, confirm: &str, name: &mut String, act: &mut Actions, done: impl FnOnce(String) -> Action) {
    let p = pal(ui);
    line(ui, title, 18.0, Weight::Semibold, p.text);
    field(ui, "Nombre");
    let id = Id::unique("nombre-carpeta");
    let border = if ui.memory(|m| m.has_focus(id)) { p.accent_text } else { p.border_strong };
    let out = TextEdit::singleline(name)
        .id(id)
        .char_limit(80)
        .font(font(14.0, Weight::Regular))
        .hint_text(text("Ej. Facturas Q4", 14.0, Weight::Regular, p.text_2))
        .desired_width(f32::INFINITY)
        .frame(Frame::new().fill(p.surface).stroke(Stroke::new(1.5, border)).corner_radius(8).inner_margin(Margin::symmetric(12, 10)))
        .show(ui);
    let first = Id::unique("nombre-carpeta-abierto");
    let frame = ui.ctx().cumulative_frame_nr();
    // Primer fotograma del diálogo: foco y todo el nombre seleccionado.
    let last = ui.data(|d| d.get_temp::<u64>(first)).unwrap_or(0);
    ui.data_mut(|d| d.insert_temp(first, frame));
    if frame > last + 1 {
        out.response.request_focus();
        let mut state = out.state.clone();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::select_all(&out.galley)));
        state.store(ui.ctx(), out.response.id);
    }
    ui.add_space(18.0);
    let ok = !name.trim().is_empty();
    let enter = ok && ui.input(|i| i.key_pressed(Key::Enter));
    footer(ui, |ui| {
        if ui.add_enabled(ok, Btn::new(confirm).primary()).clicked() || enter {
            act.push(done(name.trim().to_owned()));
        }
        cancel(ui, act);
    });
}
