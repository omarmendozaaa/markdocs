use super::Actions;
use crate::app::{Action, Dialog};
use crate::theme::{Weight, font, pal, text};
use crate::widgets::{Btn, Icon, dashed, pill, within, wrapped};
use eframe::egui::{
    Align, Align2, CursorIcon, Label, Layout, Rect, Role, ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};

pub fn show(ui: &mut Ui, act: &mut Actions) {
    let p = pal(ui);
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.set_max_width(920.0_f32.min(ui.available_width() - 48.0));
            // Centrado vertical si la ventana es alta.
            ui.add_space(((ui.ctx().content_rect().height() - 700.0) / 2.0).max(40.0));
            ui.add(Label::new(text("Convierte tus documentos a Markdown", 32.0, Weight::Bold, p.text)));
            ui.add_space(10.0);
            ui.add(Label::new(text(
                "Tablas, títulos, listas y texto escaneado se conservan. Todo se procesa en este equipo.",
                15.0,
                Weight::Regular,
                p.text_2,
            )));
            ui.add_space(32.0);

            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 260.0), Sense::hover());
            dashed(ui, rect, 16.0, p.accent_soft, Stroke::new(2.0, p.drop));
            let tile = Rect::from_center_size(pos2(rect.center().x, rect.top() + 66.0), vec2(64.0, 64.0));
            ui.painter().rect_filled(tile, 16, p.accent_tint);
            Icon::Upload.paint(ui, tile.center(), 30.0, p.accent_text);
            ui.painter().text(
                pos2(rect.center().x, rect.top() + 124.0),
                Align2::CENTER_CENTER,
                "Suelta aquí archivos o carpetas completas",
                font(18.0, Weight::Semibold),
                p.text,
            );
            ui.painter().text(pos2(rect.center().x, rect.top() + 153.0), Align2::CENTER_CENTER, "o", font(13.0, Weight::Regular), p.text_2);
            let actions = Rect::from_center_size(pos2(rect.center().x, rect.top() + 198.0), vec2(330.0, 44.0));
            within(ui, actions, "acciones", crate::widgets::row(), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if ui.add(Btn::new("Elegir archivos…").primary().big().width(160.0)).clicked() {
                    act.push(Action::AddFiles);
                }
                if ui.add(Btn::new("Elegir carpeta…").big().width(160.0)).clicked() {
                    act.push(Action::ImportFolder);
                }
            });
            ui.add_space(32.0);

            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 156.0), Sense::hover());
            let w = (rect.width() - 32.0) / 3.0;
            let cards = [
                (Icon::File, "Conversión rápida", "Archivos sueltos. El .md queda junto a cada original.", Action::AddFiles),
                (
                    Icon::Folder,
                    "Carpeta del equipo",
                    "Convierte todo lo que hay dentro, incluidas subcarpetas, replicando la estructura.",
                    Action::ImportFolder,
                ),
                (
                    Icon::FolderPlus,
                    "Crear carpeta de proyecto",
                    "Agrupa archivos de distintos orígenes y conviértelos juntos cuando quieras.",
                    Action::Open(Dialog::New(String::new())),
                ),
            ];
            for (i, (icon, name, about, action)) in cards.into_iter().enumerate() {
                let r = Rect::from_min_size(rect.min + vec2(i as f32 * (w + 16.0), 0.0), vec2(w, rect.height()));
                let resp = ui.interact(r, ui.scope_id().with(name), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
                let c = if resp.hovered() || resp.has_focus() { p.drop } else { p.border };
                ui.painter().rect(r, 12, p.surface, Stroke::new(1.0, c), StrokeKind::Inside);
                icon.paint(ui, r.min + vec2(31.0, 31.0), 22.0, p.accent_text);
                ui.painter().text(r.min + vec2(20.0, 62.0), Align2::LEFT_CENTER, name, font(15.0, Weight::Semibold), p.text);
                within(ui, Rect::from_min_max(r.min + vec2(20.0, 78.0), r.max - vec2(16.0, 6.0)), name, crate::widgets::column(), |ui| {
                    wrapped(ui, about, 13.0, p.text_2)
                });
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    act.push(action);
                }
            }
            ui.add_space(28.0);

            // egui no centra filas de anchura variable: se mide y se repite.
            let id = ui.scope_id().with("formatos");
            let width = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(760.0);
            let left = ((ui.available_width() - width) / 2.0).max(0.0);
            let row = ui.allocate_ui_with_layout(vec2(ui.available_width(), 24.0), Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(left);
                let start = ui.cursor().left();
                ui.add(Label::new(text("Formatos admitidos", 12.0, Weight::Regular, p.text_2)));
                for (label, ext) in [
                    ("PDF", "pdf"),
                    ("DOCX · ODT · EPUB", "docx"),
                    ("XLSX · ODS · CSV", "xlsx"),
                    ("PPTX · ODP", "pptx"),
                    ("HTML · AsciiDoc · MD", "html"),
                    ("PNG · JPG · TIFF · WEBP", "png"),
                ] {
                    pill(ui, label, ext);
                }
                ui.min_rect().right() - start
            });
            if (row.inner - width).abs() > 1.0 {
                ui.data_mut(|d| d.insert_temp(id, row.inner));
                ui.ctx().request_repaint();
            }
            ui.add_space(40.0);
        });
    });
}
