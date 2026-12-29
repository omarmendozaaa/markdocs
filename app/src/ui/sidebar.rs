use super::Actions;
use crate::app::{Action, App, Dialog, View};
use crate::theme::{Weight, font, pal, text};
use crate::widgets::{Btn, Icon, caption, icon_btn, line, row, row_end, within, wrapped};
use eframe::egui::{self, CursorIcon, Frame, Label, Margin, Popup, Rect, Role, ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};

pub fn show(app: &App, ui: &mut Ui, act: &mut Actions) {
    super::edge(ui, true);
    let w = ui.available_width();
    if ui.add(Btn::new("Agregar archivos").icon(Icon::Upload).primary().height(44.0).width(w)).clicked() {
        act.push(Action::AddFiles);
    }
    ui.add_space(8.0);
    if ui.add(Btn::new("Importar carpeta").icon(Icon::FolderIn).height(40.0).width(w)).clicked() {
        act.push(Action::ImportFolder);
    }
    ui.add_space(16.0);

    let footer = 132.0;
    let list = Rect::from_min_max(ui.cursor().min, pos2(ui.max_rect().right(), ui.max_rect().bottom() - footer));
    within(ui, list, "carpetas", crate::widgets::column(), |ui| {
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            title(ui, "BIBLIOTECA", None);
            nav(ui, Icon::Clock, "Recientes", None, app.view == View::Recent, false, || Action::View(View::Recent), act);
            nav(
                ui,
                Icon::FileCheck,
                "Convertidos",
                Some(app.listing.done),
                app.view == View::Done,
                false,
                || Action::View(View::Done),
                act,
            );
            ui.add_space(16.0);
            title(ui, "MIS CARPETAS", Some(act));
            for f in &app.lib.data.folders {
                let count = app.listing.counts.get(&f.id).copied().unwrap_or(0);
                let r = nav(
                    ui,
                    Icon::Folder,
                    &f.name,
                    Some(count),
                    app.folder_id() == Some(&f.id),
                    true,
                    || Action::View(View::Folder(f.id.clone())),
                    act,
                );
                let at = Rect::from_center_size(pos2(r.right() - 18.0, r.center().y), vec2(28.0, 28.0));
                let id = ui.scope_id().with(("menu", &f.id));
                let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
                let over = ui.rect_contains_pointer(r);
                if over || open {
                    let more = within(ui, at, ("mas", &f.id), row(), |ui| {
                        icon_btn(ui, Icon::More, &format!("Opciones de {}", f.name), 16.0, pal(ui).text)
                    });
                    let shown = Popup::menu(&more).width(180.0).show(|ui| {
                        if ui.add(Btn::new("Cambiar nombre").menu()).clicked() {
                            act.push(Action::Open(Dialog::Rename(f.id.clone(), f.name.clone())));
                        }
                        if ui.add(Btn::new("Quitar carpeta").menu().color(pal(ui).err_strong)).clicked() {
                            act.push(Action::Open(Dialog::Delete(f.id.clone())));
                        }
                    });
                    ui.data_mut(|d| d.insert_temp(id, shown.is_some()));
                }
            }
            ui.add_space(6.0);
            new_folder(ui, act);
        });
    });

    let p = pal(ui);
    let foot = Rect::from_min_max(pos2(list.left(), list.bottom() + 12.0), ui.max_rect().max);
    within(ui, foot, "pie", crate::widgets::column(), |ui| {
        Frame::new().fill(p.muted).corner_radius(8).inner_margin(Margin::symmetric(10, 11)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, p.ok);
                line(ui, "Motor local listo", 12.0, Weight::Semibold, p.text_3);
            });
            ui.add_space(3.0);
            wrapped(ui, "Tus archivos se procesan en este equipo.", 12.0, p.text_2);
        });
        ui.add_space(8.0);
        nav(ui, Icon::Settings, "Ajustes", None, false, false, || Action::Open(Dialog::Settings), act);
    });
}

fn title(ui: &mut Ui, label: &str, plus: Option<&mut Actions>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    let p = pal(ui);
    within(ui, rect.with_min_x(rect.left() + 10.0), label, row(), |ui| {
        ui.add(Label::new(text(label, 11.0, Weight::Semibold, p.text_2).extra_letter_spacing(0.5)))
    });
    if let Some(act) = plus {
        within(ui, rect.with_max_x(rect.right() - 4.0), "nueva", row_end(), |ui| {
            if icon_btn(ui, Icon::Plus, "Nueva carpeta", 16.0, p.text).clicked() {
                act.push(Action::Open(Dialog::New(String::new())));
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn nav(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    count: Option<usize>,
    active: bool,
    menu: bool,
    go: impl FnOnce() -> Action,
    act: &mut Actions,
) -> Rect {
    let p = pal(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    ui.add_space(2.0);
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, active, label));
    let over = ui.rect_contains_pointer(rect);
    if active || over || r.has_focus() {
        ui.painter().rect_filled(rect, 6, if active { p.selected } else { p.hover });
    }
    icon.paint(ui, pos2(rect.left() + 18.0, rect.center().y), 16.0, if active { p.accent_text } else { p.text_2 });
    let mut right = rect.right() - 10.0;
    if menu && over {
        right -= 26.0;
    } else if let Some(n) = count {
        let r = ui.painter().text(
            pos2(right, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            n.to_string(),
            font(12.0, Weight::Regular),
            p.text_2,
        );
        right = r.left() - 8.0;
    }
    let inner = Rect::from_min_max(pos2(rect.left() + 36.0, rect.top()), pos2(right, rect.bottom()));
    caption(ui, inner, label, 14.0, if active { Weight::Semibold } else { Weight::Regular }, p.text);
    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        act.push(go());
    }
    rect
}

fn new_folder(ui: &mut Ui, act: &mut Actions) {
    let p = pal(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Nueva carpeta"));
    let fill = if r.hovered() { p.hover } else { egui::Color32::TRANSPARENT };
    crate::widgets::dashed(ui, rect, 6.0, fill, Stroke::new(1.0, p.border_strong));
    Icon::Plus.paint(ui, pos2(rect.left() + 18.0, rect.center().y), 16.0, p.text_2);
    ui.painter().text(
        pos2(rect.left() + 36.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "Nueva carpeta",
        font(13.0, Weight::Regular),
        p.text_2,
    );
    if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        act.push(Action::Open(Dialog::New(String::new())));
    }
}
