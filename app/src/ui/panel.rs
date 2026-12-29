use super::Actions;
use crate::app::{Action, App};
use crate::model::{Images, Options, Status};
use crate::theme::{Weight, pal};
use crate::util::plural;
use crate::widgets::{Btn, Icon, checkbox, column, icon_btn, line, progress, row, row_end, segmented, within, wrapped};
use eframe::egui::{Color32, Frame, Margin, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use markdocs_engine::Progress;

const IMAGES: [(Images, &str, &str); 3] = [
    (Images::Referenced, "Referenciar", "Guarda las imágenes como archivos junto al .md"),
    (Images::Embedded, "Incrustar", "Incluye las imágenes dentro del .md en base64"),
    (Images::Placeholder, "Omitir", "Deja solo un marcador donde había una imagen"),
];

pub fn show(app: &App, ui: &mut Ui, pad: i8, act: &mut Actions) {
    super::edge(ui, false);
    ScrollArea::vertical().content_margin(Margin::symmetric(pad, 0)).auto_shrink(false).show(ui, |ui| {
        ui.add_space(20.0);
        output(app, ui, act);
        ui.add_space(24.0);
        queue(app, ui, act);
        ui.add_space(20.0);
    });
}

/// Ruta en un recuadro con un botón «Cambiar» a la derecha.
pub fn path_box(ui: &mut Ui, label: &str, mono: bool) -> bool {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    ui.painter().rect(rect, 8, p.surface_2, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let button = Rect::from_min_max(pos2(rect.right() - 74.0, rect.top()), rect.max - vec2(10.0, 0.0));
    let words = Rect::from_min_max(rect.min + vec2(10.0, 0.0), pos2(button.left() - 6.0, rect.bottom()));
    let (size, weight) = if mono { (11.5, Weight::Mono) } else { (13.0, Weight::Regular) };
    within(ui, words, "ruta", row(), |ui| line(ui, label, size, weight, p.text_3));
    within(ui, button, "cambiar", row_end(), |ui| ui.add(Btn::new("Cambiar").small()).clicked())
}

fn output(app: &App, ui: &mut Ui, act: &mut Actions) {
    let p = pal(ui);
    line(ui, "Salida", 15.0, Weight::Semibold, p.text);
    ui.add_space(12.0);
    if let Some(f) = app.folder_id().and_then(|id| app.lib.folder(id)) {
        line(ui, "Guardar los .md en", 12.0, Weight::Regular, p.text_2);
        ui.add_space(6.0);
        let dir = f.output_dir.as_ref().map(|d| d.display().to_string());
        if path_box(ui, dir.as_deref().unwrap_or("Junto a cada archivo original"), dir.is_some()) {
            act.push(Action::PickFolderOutput(f.id.clone()));
        }
        if let Some(d) = &f.output_dir {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                if ui.add(Btn::new("Abrir carpeta").link()).clicked() {
                    // Aún no existe hasta la primera conversión.
                    let _ = std::fs::create_dir_all(d);
                    act.push(Action::OpenPath(d.clone()));
                }
                if ui.add(Btn::new("Junto a los originales").link()).clicked() {
                    act.push(Action::OutputBeside(f.id.clone()));
                }
            });
        }
        ui.add_space(8.0);
    }
    let o = &app.lib.data.settings.options;
    if checkbox(ui, o.ocr, "OCR en páginas escaneadas", true) {
        act.push(Action::Options(Options { ocr: !o.ocr, ..o.clone() }));
    }
    if checkbox(ui, o.tables, "Reconstruir tablas", true) {
        act.push(Action::Options(Options { tables: !o.tables, ..o.clone() }));
    }
    ui.add_space(8.0);
    line(ui, "Imágenes", 12.0, Weight::Regular, p.text_2);
    ui.add_space(6.0);
    let w = ui.available_width();
    if let Some(images) = segmented(ui, w, o.images, &IMAGES) {
        act.push(Action::Options(Options { images, ..o.clone() }));
    }
}

/// Fila de 44 px con botón a la derecha; devuelve si se pulsó.
#[allow(clippy::too_many_arguments)]
fn flat(
    ui: &mut Ui,
    salt: &str,
    name: &str,
    fill: Color32,
    stroke: Color32,
    color: Color32,
    icon: Option<Icon>,
    right: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    ui.add_space(8.0);
    ui.painter().rect(rect, 10, fill, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let mut inner = rect.shrink2(vec2(12.0, 0.0));
    if let Some(i) = icon {
        i.paint(ui, pos2(inner.left() + 8.0, inner.center().y), 16.0, color);
        inner.min.x += 26.0;
    }
    let mut used = inner.right();
    let clicked = within(ui, inner, (salt, "boton"), row_end(), |ui| {
        let c = right(ui);
        used = ui.min_rect().left();
        c
    });
    let name_color = if icon.is_some() { pal(ui).text } else { color };
    within(ui, inner.with_max_x(used - 8.0), (salt, "nombre"), row(), |ui| line(ui, name, 13.0, Weight::Regular, name_color));
    clicked
}

fn queue(app: &App, ui: &mut Ui, act: &mut Actions) {
    let p = pal(ui);
    let files: Vec<_> = app.tracked.iter().filter_map(|id| app.lib.file(id)).collect();
    let of = |s: Status| files.iter().filter(move |f| f.status == s);
    let finished: Vec<_> = files.iter().rev().filter(|f| matches!(f.status, Status::Done | Status::Error)).collect();
    let waiting = of(Status::Queued).count();
    let total = waiting + finished.len() + of(Status::Converting).count();

    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    within(ui, rect, "cola", row(), |ui| line(ui, "Cola de conversión", 15.0, Weight::Semibold, p.text));
    if total > 0 {
        within(ui, rect, "cuenta", row_end(), |ui| line(ui, &format!("{} de {total}", finished.len()), 12.0, Weight::Regular, p.text_2));
    }
    ui.add_space(12.0);
    if total == 0 {
        wrapped(ui, "Aquí verás el progreso cuando conviertas archivos.", 12.0, p.text_2);
        return;
    }

    for f in of(Status::Converting) {
        let (value, stage) = match app.queue.progress(&f.id) {
            Some(Progress::Converting { page, total }) if total > 1 => {
                (Some(page as f32 / total as f32), format!("Página {page} de {total}"))
            }
            Some(Progress::Writing) => (Some(1.0), "Escribiendo Markdown…".into()),
            Some(Progress::Converting { .. }) => (None, "Analizando el documento…".into()),
            _ => (None, "Abriendo el documento…".into()),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 84.0), Sense::hover());
        ui.add_space(8.0);
        ui.painter().rect(rect, 10, p.surface, Stroke::new(1.0, p.border), StrokeKind::Inside);
        let inner = rect.shrink(12.0);
        let top = inner.with_max_y(inner.top() + 28.0);
        within(ui, top.with_max_x(top.right() - 34.0), "actual", row(), |ui| line(ui, &f.name, 13.0, Weight::Semibold, p.text));
        within(ui, top, "cancelar", row_end(), |ui| {
            if icon_btn(ui, Icon::X, &format!("Cancelar {}", f.name), 14.0, p.text).on_hover_text("Cancelar").clicked() {
                act.push(Action::Cancel(vec![f.id.clone()]));
            }
        });
        within(ui, inner.with_min_y(top.bottom() + 5.0), "avance", column(), |ui| {
            progress(ui, value, &format!("Convirtiendo {}", f.name));
            ui.add_space(6.0);
            line(ui, &stage, 12.0, Weight::Regular, p.text_2);
        });
    }

    for f in of(Status::Queued).take(4) {
        let quit = flat(ui, &f.id, &f.name, p.surface, p.border, p.text_2, None, |ui| {
            icon_btn(ui, Icon::X, &format!("Quitar {} de la cola", f.name), 14.0, p.text).on_hover_text("Quitar de la cola").clicked()
        });
        if quit {
            act.push(Action::Cancel(vec![f.id.clone()]));
        }
    }
    if waiting > 4 {
        line(ui, &format!("y {} más en espera", waiting - 4), 12.0, Weight::Regular, p.text_2);
        ui.add_space(8.0);
    }

    for f in finished.iter().take(8) {
        if f.status == Status::Done {
            if flat(ui, &f.id, &f.name, p.ok_bg, Color32::TRANSPARENT, p.ok, Some(Icon::Check), |ui| {
                ui.add(Btn::new("Ver .md").link().color(p.ok)).clicked()
            }) {
                act.push(Action::Preview(f.id.clone()));
            }
            continue;
        }
        Frame::new().fill(p.err_bg).corner_radius(10).inner_margin(12).show(ui, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
            Icon::Alert.paint(ui, pos2(rect.left() + 8.0, rect.center().y), 16.0, p.err);
            within(ui, rect, ("reintentar", &f.id), row_end(), |ui| {
                if ui.add(Btn::new("Reintentar").small().danger()).clicked() {
                    act.push(Action::Convert(vec![f.id.clone()]));
                }
            });
            within(ui, Rect::from_min_max(rect.min + vec2(26.0, 0.0), rect.max - vec2(88.0, 0.0)), ("nombre", &f.id), row(), |ui| {
                line(ui, &f.name, 13.0, Weight::Regular, p.text)
            });
            ui.add_space(4.0);
            wrapped(ui, f.error.as_deref().unwrap_or("Error desconocido"), 12.0, p.err_strong);
        });
        ui.add_space(8.0);
    }
    if finished.len() > 8 {
        line(ui, &format!("y {}", plural(finished.len() - 8, "terminado más", "terminados más")), 12.0, Weight::Regular, p.text_2);
    }
    if !finished.is_empty() && ui.add(Btn::new("Limpiar terminados").link()).clicked() {
        act.push(Action::ClearFinished);
    }
}
