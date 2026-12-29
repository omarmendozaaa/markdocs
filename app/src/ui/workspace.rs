use super::Actions;
use crate::app::{Action, App, View};
use crate::model::Status;
use crate::theme::{Weight, font, pal, text};
use crate::util;
use crate::widgets::{Btn, Icon, badge, checkbox, chip, column, dashed, icon_btn, line, row, row_end, within, wrapped};
use eframe::egui::{Align2, Frame, Label, Margin, Popup, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

const ROW_H: f32 = 52.0;

pub fn show(app: &mut App, ui: &mut Ui, narrow: bool, pad: i8, act: &mut Actions) {
    ScrollArea::vertical().content_margin(Margin::symmetric(pad, 0)).auto_shrink(false).show(ui, |ui| {
        ui.add_space(20.0);
        head(app, ui, narrow);
        ui.add_space(16.0);
        if app.folder_id().is_some() {
            dropzone(ui, narrow, act);
            ui.add_space(16.0);
        }
        toolbar(app, ui, narrow, act);
        ui.add_space(12.0);
        table(app, ui, narrow, act);
        if app.folder_id().is_some() && !app.listing.rows.is_empty() {
            ui.add_space(14.0);
            wrapped(
                ui,
                "Sin selección, el botón convierte lo pendiente de la carpeta. Doble clic en un archivo convertido abre su Markdown.",
                12.0,
                pal(ui).text_2,
            );
        }
        ui.add_space(20.0);
    });
}

fn head(app: &mut App, ui: &mut Ui, narrow: bool) {
    let p = pal(ui);
    let (crumb, title) = match &app.view {
        View::Folder(id) => ("Mis carpetas  ›", app.lib.folder(id).map_or("", |f| &f.name)),
        View::Done => ("Biblioteca  ›", "Convertidos"),
        View::Recent => ("Biblioteca  ›", "Recientes"),
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
    let search = Rect::from_min_max(
        pos2(rect.right() - if narrow { 200.0 } else { 260.0 }, rect.center().y - 18.0),
        pos2(rect.right(), rect.center().y + 18.0),
    );
    within(ui, rect.with_max_x(search.left() - 12.0), "titulo", column(), |ui| {
        line(ui, crumb, 12.0, Weight::Regular, p.text_2);
        ui.add_space(2.0);
        line(ui, title, 24.0, Weight::Semibold, p.text);
    });
    let id = ui.scope_id().with("buscar");
    let border = if ui.memory(|m| m.has_focus(id)) { p.accent_text } else { p.border_strong };
    ui.painter().rect(search, 8, p.surface, Stroke::new(1.0, border), StrokeKind::Inside);
    Icon::Search.paint(ui, pos2(search.left() + 20.0, search.center().y), 16.0, p.text_2);
    within(ui, Rect::from_min_max(pos2(search.left() + 34.0, search.top()), search.max - vec2(8.0, 0.0)), "campo", row(), |ui| {
        let edit = TextEdit::singleline(&mut app.query)
            .id(id)
            .frame(Frame::NONE)
            .font(font(13.0, Weight::Regular))
            .hint_text(text("Buscar por nombre", 13.0, Weight::Regular, p.text_2))
            .align(eframe::egui::Align2::LEFT_CENTER)
            .min_size(vec2(0.0, 34.0))
            .desired_width(f32::INFINITY);
        ui.add(edit);
    });
}

fn dropzone(ui: &mut Ui, narrow: bool, act: &mut Actions) {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::hover());
    dashed(ui, rect, 12.0, p.accent_soft, Stroke::new(1.5, p.drop));
    let tile = Rect::from_min_size(rect.min + vec2(20.0, 16.0), vec2(44.0, 44.0));
    ui.painter().rect_filled(tile, 10, p.accent_tint);
    Icon::Upload.paint(ui, tile.center(), 22.0, p.accent_text);
    let button = Rect::from_min_max(pos2(rect.right() - 110.0, rect.top()), rect.max - vec2(20.0, 0.0));
    within(ui, button, "examinar", row_end(), |ui| {
        if ui.add(Btn::new("Examinar…")).clicked() {
            act.push(Action::AddFiles);
        }
    });
    let h = if narrow { 20.0 } else { 40.0 };
    let words = Rect::from_min_max(
        pos2(tile.right() + 16.0, rect.center().y - h / 2.0),
        pos2(button.left() - 8.0, rect.center().y + h / 2.0 + 2.0),
    );
    within(ui, words, "texto", column(), |ui| {
        line(ui, "Arrastra archivos o carpetas aquí", 14.0, Weight::Semibold, p.text);
        if !narrow {
            ui.add_space(4.0);
            line(
                ui,
                "PDF · DOCX · XLSX · PPTX · HTML · imágenes · CSV — las subcarpetas conservan su estructura",
                13.0,
                Weight::Regular,
                p.text_2,
            );
        }
    });
}

fn toolbar(app: &mut App, ui: &mut Ui, narrow: bool, act: &mut Actions) {
    let files = &app.lib.data.files;
    let rows = &app.listing.rows;
    let selected: Vec<_> = rows.iter().map(|&i| &files[i]).filter(|f| app.picked.contains(&f.id)).collect();
    let n = selected.len();
    let ids: Vec<String> = selected.iter().map(|f| f.id.clone()).collect();

    // Sin selección, el botón actúa sobre toda la lista: primero lo pendiente
    // y lo fallido; si ya está todo convertido, todo de nuevo.
    let idle: Vec<_> = rows.iter().map(|&i| &files[i]).filter(|f| !f.status.busy()).collect();
    let todo: Vec<_> = idle.iter().filter(|f| f.status != Status::Done).copied().collect();
    let scope = if app.folder_id().is_some() { " carpeta" } else { " lista" };
    // En ventanas estrechas no cabe el texto completo.
    let (scope, pending, to_md) = if narrow { ("", "", "") } else { (scope, " pendientes", " a Markdown") };
    let (targets, label) = if n > 0 {
        (selected.iter().filter(|f| !f.status.busy()).copied().collect(), format!("Convertir {n}{to_md}"))
    } else if todo.is_empty() && !idle.is_empty() {
        let label = format!("Reconvertir{scope} ({})", idle.len());
        (idle, label)
    } else {
        let label = if todo.len() == idle.len() {
            format!("Convertir{scope} ({})", todo.len())
        } else {
            format!("Convertir{pending} ({})", todo.len())
        };
        (todo, label)
    };
    let targets: Vec<String> = targets.iter().map(|f| f.id.clone()).collect();

    let all = n > 0 && n == rows.len();
    let mut toggle_all = false;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
    within(ui, rect.with_min_x(rect.left() + 26.0), "seleccion", row(), |ui| {
        let label = if n == 0 { "Seleccionar todo".into() } else { util::plural(n, "seleccionado", "seleccionados") };
        ui.add_enabled_ui(!rows.is_empty(), |ui| toggle_all = checkbox(ui, all, &label, true));
    });
    within(ui, rect, "botones", row_end(), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if ui.add_enabled(!targets.is_empty(), Btn::new(label).icon(Icon::Logo).primary()).clicked() {
            act.push(Action::Convert(targets));
        }
        let remove = ui.add_enabled(n > 0, Btn::new("Quitar").icon(Icon::Trash));
        if remove.on_hover_text("Quita los archivos de Markdocs. No borra nada del disco.").clicked() {
            act.push(Action::Remove(ids.clone()));
        }
        let mover = ui.add_enabled(n > 0, Btn::new("Mover a…").icon(Icon::Move));
        Popup::menu(&mover).width(200.0).show(|ui| {
            ScrollArea::vertical().max_height(290.0).show(ui, |ui| {
                let mut any = false;
                for f in app.lib.data.folders.iter().filter(|f| app.folder_id() != Some(&f.id)) {
                    any = true;
                    let name = if f.name.chars().count() > 40 { f.name.chars().take(39).chain(['…']).collect() } else { f.name.clone() };
                    if ui.add(Btn::new(name).menu()).clicked() {
                        act.push(Action::Move(ids.clone(), f.id.clone()));
                    }
                }
                if !any {
                    ui.add_space(8.0);
                    ui.add(Label::new(text("  No hay otras carpetas.", 12.0, Weight::Regular, pal(ui).text_2)));
                    ui.add_space(8.0);
                }
            });
        });
    });
    if toggle_all {
        app.picked = if all { Default::default() } else { app.listing.rows.iter().map(|&i| app.lib.data.files[i].id.clone()).collect() };
    }
}

fn table(app: &mut App, ui: &mut Ui, narrow: bool, act: &mut Actions) {
    let p = pal(ui);
    let n = app.listing.rows.len();
    let body = if n == 0 { 100.0 } else { n as f32 * ROW_H };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0 + body), Sense::hover());
    ui.painter().rect(rect, 12, p.surface, Stroke::new(1.0, p.border), StrokeKind::Inside);

    // Columnas de derecha a izquierda; el nombre ocupa el resto.
    let mut x = rect.right() - 12.0;
    let mut col = |w: f32| {
        x -= w;
        (x, x + w)
    };
    let action = col(if narrow { 64.0 } else { 84.0 });
    let date = if narrow { None } else { Some(col(110.0)) };
    let status = col(if narrow { 128.0 } else { 132.0 });
    let pages = if narrow { None } else { Some(col(70.0)) };
    let size = if narrow { None } else { Some(col(84.0)) };
    let name = (rect.left() + 12.0 + if narrow { 40.0 } else { 44.0 }, x);

    let head = rect.with_max_y(rect.top() + 40.0);
    let titles = [(Some(name), "Nombre"), (size, "Tamaño"), (pages, "Págs."), (Some(status), "Estado"), (date, "Modificado")];
    for (c, label) in titles {
        if let Some(c) = c {
            ui.painter().text(pos2(c.0, head.center().y), Align2::LEFT_CENTER, label, font(12.0, Weight::Semibold), p.text_2);
        }
    }
    ui.painter().hline(rect.x_range().shrink(1.0), head.bottom(), Stroke::new(1.0, p.border));

    if n == 0 {
        let msg = if !app.query.trim().is_empty() {
            "Ningún archivo coincide con la búsqueda."
        } else if app.folder_id().is_some() {
            "Esta carpeta está vacía. Arrastra archivos aquí o usa «Agregar archivos»."
        } else {
            "Todavía no hay nada que mostrar aquí."
        };
        ui.painter().text(pos2(rect.center().x, head.bottom() + 50.0), Align2::CENTER_CENTER, msg, font(13.0, Weight::Regular), p.text_2);
    }

    let mut toggled = None;
    for (k, &i) in app.listing.rows.iter().enumerate() {
        let f = &app.lib.data.files[i];
        let r = Rect::from_min_size(pos2(rect.left(), head.bottom() + k as f32 * ROW_H), vec2(rect.width(), ROW_H));
        // Con miles de archivos solo se dibuja lo que se ve.
        if !ui.is_rect_visible(r) {
            continue;
        }
        let picked = app.picked.contains(&f.id);
        let resp = ui.interact(r, ui.scope_id().with(&f.id), Sense::click() - Sense::FOCUSABLE);
        if picked || ui.rect_contains_pointer(r) {
            let radius = if k + 1 == n { 11 } else { 0 };
            let corners = eframe::egui::CornerRadius { sw: radius, se: radius, ..Default::default() };
            ui.painter().rect_filled(r.shrink2(vec2(1.0, 1.0)), corners, if picked { p.accent_soft } else { p.surface_2 });
        }
        if k + 1 < n {
            ui.painter().hline(r.x_range().shrink(1.0), r.bottom(), Stroke::new(1.0, p.border_soft));
        }
        if resp.double_clicked() && f.output_path.is_some() {
            act.push(Action::Preview(f.id.clone()));
        }
        let cell = |c: (f32, f32)| Rect::from_min_max(pos2(c.0, r.top()), pos2(c.1, r.bottom()));
        within(ui, cell((r.left() + 26.0, name.0)), ("sel", &f.id), row(), |ui| {
            if checkbox(ui, picked, &format!("Seleccionar {}", f.name), false) {
                toggled = Some(f.id.clone());
            }
        });
        let b = cell(name);
        within(ui, b, ("tipo", &f.id), row(), |ui| badge(ui, &f.ext, vec2(44.0, 28.0)));
        let sub = match (&f.status, app.folder_id()) {
            (Status::Error, _) => f.error.clone().unwrap_or_default(),
            (_, Some(_)) => f.rel_dir.display().to_string(),
            _ => app.lib.folder(&f.folder_id).map(|x| x.name.clone()).unwrap_or_default(),
        };
        let h = if sub.is_empty() { 18.0 } else { 35.0 };
        let words = Rect::from_min_max(pos2(b.left() + 56.0, r.center().y - h / 2.0), pos2(b.right() - 12.0, r.center().y + h / 2.0));
        within(ui, words, ("nombre", &f.id), column(), |ui| {
            line(ui, &f.name, 14.0, Weight::Regular, p.text).on_hover_text(f.path.display().to_string());
            if !sub.is_empty() {
                ui.add_space(2.0);
                line(ui, &sub, 12.0, Weight::Regular, if f.status == Status::Error { p.err_strong } else { p.text_2 });
            }
        });
        let small = |c: Option<(f32, f32)>, t: String| {
            if let Some(c) = c {
                ui.painter().text(pos2(c.0, r.center().y), Align2::LEFT_CENTER, t, font(13.0, Weight::Regular), p.text_2);
            }
        };
        small(size, util::size(f.size));
        small(pages, f.pages.filter(|p| *p > 0).map_or("—".into(), |p| p.to_string()));
        small(date, util::date(f.mtime));
        within(ui, cell(status), ("estado", &f.id), row(), |ui| chip(ui, f.status, None, f.status.label()));
        within(ui, cell(action), ("accion", &f.id), row_end(), |ui| {
            if f.status.busy() {
                if icon_btn(ui, Icon::X, &format!("Cancelar {}", f.name), 16.0, p.text).on_hover_text("Cancelar").clicked() {
                    act.push(Action::Cancel(vec![f.id.clone()]));
                }
            } else if f.output_path.is_some() && ui.add(Btn::new("Ver .md").link()).clicked() {
                act.push(Action::Preview(f.id.clone()));
            }
        });
    }
    if let Some(id) = toggled
        && !app.picked.remove(&id)
    {
        app.picked.insert(id);
    }
}
