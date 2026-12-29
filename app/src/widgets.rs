//! Controles propios, pintados con la paleta de la app.

use crate::model::Status;
use crate::theme::{Palette, Weight, font, pal, text};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Frame, Image, Label, Margin, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind,
    Ui, UiBuilder, Widget, WidgetInfo, pos2, vec2,
};

macro_rules! icons {
    ($($name:ident $width:literal $body:literal;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name,)* }
        impl Icon {
            fn svg(self) -> (&'static str, &'static [u8]) {
                match self { $(Icon::$name => (
                    concat!("bytes://", stringify!($name), ".svg"),
                    concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-linecap="round" stroke-linejoin="round" stroke-width=""##, $width, r#"">"#, $body, "</svg>").as_bytes(),
                ),)* }
            }
        }
    };
}

icons! {
    Logo "2.6" r#"<path d="M4 18V6l5 6 5-6v12"/><path d="M19 8v10M16 15l3 3 3-3"/>"#;
    Upload "1.8" r#"<path d="M12 15V3M7 8l5-5 5 5"/><path d="M3 15v4a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-4"/>"#;
    Folder "1.8" r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#;
    FolderIn "1.8" r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M12 11v5M9.5 13.5 12 11l2.5 2.5"/>"#;
    FolderPlus "1.8" r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M12 10v6M9 13h6"/>"#;
    Move "1.8" r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="M10 13h6M13 10l3 3-3 3"/>"#;
    File "1.8" r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/>"#;
    FileCheck "1.8" r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M9 15l2 2 4-4"/>"#;
    Clock "1.8" r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"#;
    Plus "2" r#"<path d="M12 5v14M5 12h14"/>"#;
    Minus "2" r#"<path d="M5 12h14"/>"#;
    Search "2" r#"<circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/>"#;
    Trash "1.8" r#"<path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3"/>"#;
    Check "2.4" r#"<path d="M5 12l5 5 9-10"/>"#;
    Alert "2" r#"<circle cx="12" cy="12" r="9"/><path d="M12 8v5M12 16.5v.01"/>"#;
    X "2" r#"<path d="M6 6l12 12M18 6 6 18"/>"#;
    Back "2" r#"<path d="M15 18l-6-6 6-6"/>"#;
    Copy "2" r#"<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>"#;
    More "2.4" r#"<path d="M5 12h.01M12 12h.01M19 12h.01"/>"#;
    Settings "1.8" r#"<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>"#;
}

impl Icon {
    pub fn paint(self, ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
        let (uri, bytes) = self.svg();
        let rect = Rect::from_center_size(center, vec2(size, size));
        Image::from_bytes(uri, bytes).fit_to_exact_size(rect.size()).tint(color).paint_at(ui, rect);
    }
}

fn focus_ring(ui: &Ui, r: &Response, radius: u8) {
    // Solo al navegar con teclado: un clic también da el foco.
    if r.has_focus() && !ui.input(|i| i.pointer.any_down()) && ui.memory(|m| m.focused() == Some(r.id)) && keyboard_mode(ui) {
        let c = pal(ui).accent_text;
        ui.painter().rect_stroke(r.rect.expand(2.0), radius + 2, Stroke::new(2.0, c), StrokeKind::Outside);
    }
}

/// ¿Lo último que usó el usuario para moverse fue el teclado?
fn keyboard_mode(ui: &Ui) -> bool {
    let id = egui::Id::unique("keyboard-mode");
    let (tab, click) = ui.input(|i| (i.key_pressed(egui::Key::Tab), i.pointer.any_pressed()));
    ui.data_mut(|d| {
        let v = d.get_temp_mut_or_default::<bool>(id);
        *v = (*v || tab) && !click;
        *v
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    Primary,
    Danger,
    Link,
    Menu,
}

pub struct Btn {
    label: String,
    icon: Option<Icon>,
    look: Look,
    height: f32,
    size: f32,
    pad: f32,
    weight: Weight,
    width: Option<f32>,
    color: Option<Color32>,
}

impl Btn {
    pub fn new(label: impl Into<String>) -> Btn {
        Btn {
            label: label.into(),
            icon: None,
            look: Look::Plain,
            height: 36.0,
            size: 13.0,
            pad: 12.0,
            weight: Weight::Regular,
            width: None,
            color: None,
        }
    }
    pub fn primary(mut self) -> Btn {
        (self.look, self.height, self.size, self.pad, self.weight) = (Look::Primary, 40.0, 14.0, 18.0, Weight::Semibold);
        self
    }
    pub fn danger(mut self) -> Btn {
        self.look = Look::Danger;
        self
    }
    pub fn small(mut self) -> Btn {
        (self.height, self.size, self.pad) = (28.0, 12.0, 10.0);
        self
    }
    pub fn big(mut self) -> Btn {
        (self.height, self.size, self.pad) = (44.0, 14.0, 20.0);
        self
    }
    pub fn link(mut self) -> Btn {
        (self.look, self.height, self.size, self.pad, self.weight) = (Look::Link, 28.0, 12.0, 0.0, Weight::Semibold);
        self
    }
    /// Opción de menú: a todo el ancho y alineada a la izquierda.
    pub fn menu(mut self) -> Btn {
        (self.look, self.height, self.pad) = (Look::Menu, 34.0, 10.0);
        self
    }
    pub fn color(mut self, c: Color32) -> Btn {
        self.color = Some(c);
        self
    }
    pub fn icon(mut self, i: Icon) -> Btn {
        self.icon = Some(i);
        self
    }
    pub fn width(mut self, w: f32) -> Btn {
        self.width = Some(w);
        self
    }
    pub fn height(mut self, h: f32) -> Btn {
        self.height = h;
        self
    }
}

impl Widget for Btn {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = pal(ui);
        let fg = self.color.unwrap_or(match self.look {
            Look::Primary => Color32::WHITE,
            Look::Danger => p.err_strong,
            Look::Link => p.accent_text,
            Look::Plain | Look::Menu => p.text,
        });
        let galley = ui.painter().layout_no_wrap(self.label.clone(), font(self.size, self.weight), fg);
        let icon = if self.icon.is_some() { 16.0 + 7.0 } else { 0.0 };
        let content = galley.size().x + icon;
        let width = match self.look {
            Look::Menu => (content + 2.0 * self.pad).max(ui.available_width()),
            _ => self.width.unwrap_or(content + 2.0 * self.pad),
        };
        let (rect, r) = ui.allocate_exact_size(vec2(width, self.height), Sense::click());
        r.widget_info(|| {
            WidgetInfo::labeled(if self.look == Look::Link { Role::Link } else { Role::Button }, ui.is_enabled(), &self.label)
        });
        if ui.is_rect_visible(rect) {
            let hot = r.hovered() && ui.is_enabled();
            let radius = if self.height <= 28.0 || self.look == Look::Menu { 6 } else { 8 };
            let border = |c| Stroke::new(1.0, c);
            let (fill, stroke) = match self.look {
                Look::Plain => (if hot { p.surface_2 } else { p.surface }, border(p.border_strong)),
                Look::Danger => (if hot { p.err_bg } else { p.surface }, border(p.err_border)),
                Look::Primary => (if hot { p.accent_hover } else { p.accent }, Stroke::NONE),
                Look::Menu => (if hot { p.hover } else { Color32::TRANSPARENT }, Stroke::NONE),
                Look::Link => (Color32::TRANSPARENT, Stroke::NONE),
            };
            ui.painter().rect(rect, radius, fill, stroke, StrokeKind::Inside);
            let x = if self.look == Look::Menu { rect.left() + self.pad } else { rect.center().x - content / 2.0 };
            if let Some(i) = self.icon {
                i.paint(ui, pos2(x + 8.0, rect.center().y), 16.0, fg);
            }
            let at = pos2(x + icon, rect.center().y - galley.size().y / 2.0);
            if self.look == Look::Link && hot {
                let y = at.y + galley.size().y;
                ui.painter().hline(at.x..=at.x + galley.size().x, y, Stroke::new(1.0, fg));
            }
            ui.painter().galley(at, galley, fg);
            focus_ring(ui, &r, radius);
        }
        if ui.is_enabled() { r.on_hover_cursor(CursorIcon::PointingHand) } else { r }
    }
}

/// Botón cuadrado solo con icono; `label` es su nombre accesible.
pub fn icon_btn(ui: &mut Ui, icon: Icon, label: &str, size: f32, color: Color32) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    if r.hovered() {
        ui.painter().rect_filled(rect, 6, pal(ui).hover);
    }
    icon.paint(ui, rect.center(), size, color);
    focus_ring(ui, &r, 6);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// Casilla con etiqueta opcional. Devuelve `true` si se pulsó.
pub fn checkbox(ui: &mut Ui, on: bool, label: &str, visible: bool) -> bool {
    let p = pal(ui);
    let galley = ui.painter().layout_no_wrap(label.into(), font(13.0, Weight::Regular), p.text_3);
    let width = if visible { 16.0 + 10.0 + galley.size().x } else { 16.0 };
    let (rect, r) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), on, label));
    let b = Rect::from_center_size(pos2(rect.left() + 8.0, rect.center().y), vec2(16.0, 16.0));
    if on {
        ui.painter().rect_filled(b, 4, p.accent);
        Icon::Check.paint(ui, b.center(), 12.0, Color32::WHITE);
    } else {
        let c = if r.hovered() { p.accent_text } else { p.text_2 };
        ui.painter().rect(b, 4, p.surface, Stroke::new(1.0, c), StrokeKind::Inside);
    }
    if visible {
        ui.painter().galley(pos2(b.right() + 10.0, rect.center().y - galley.size().y / 2.0), galley, p.text_3);
    }
    focus_ring(ui, &r, 4);
    let clicked = r.clicked();
    r.on_hover_cursor(CursorIcon::PointingHand);
    clicked
}

/// Selector de una opción entre varias. Devuelve la nueva si cambia.
pub fn segmented<T: Copy + PartialEq>(ui: &mut Ui, width: f32, current: T, options: &[(T, &str, &str)]) -> Option<T> {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 38.0), Sense::hover());
    ui.painter().rect_filled(rect, 8, p.chrome);
    let inner = rect.shrink(3.0);
    let w = (inner.width() - 4.0 * (options.len() - 1) as f32) / options.len() as f32;
    let mut picked = None;
    for (i, (value, label, hint)) in options.iter().enumerate() {
        let r = Rect::from_min_size(inner.min + vec2(i as f32 * (w + 4.0), 0.0), vec2(w, inner.height()));
        let mut resp = ui.interact(r, ui.scope_id().with(("segment", label)), Sense::click());
        let on = *value == current;
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, *label));
        if on {
            ui.painter().rect(r, 6, p.segment, Stroke::new(1.0, p.border_strong.gamma_multiply(0.6)), StrokeKind::Inside);
        }
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            font(12.0, if on { Weight::Semibold } else { Weight::Regular }),
            p.text,
        );
        focus_ring(ui, &resp, 6);
        if !hint.is_empty() {
            resp = resp.on_hover_text(*hint);
        }
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
            picked = Some(*value);
        }
    }
    picked
}

/// Una línea de texto que se recorta con «…» y se lee entera al pasar el ratón.
pub fn line(ui: &mut Ui, s: &str, size: f32, weight: Weight, color: Color32) -> Response {
    ui.add(Label::new(text(s, size, weight, color)).truncate())
}

/// Como `line`, dentro de un control que ya tiene su nombre accesible.
pub fn caption(ui: &Ui, rect: Rect, s: &str, size: f32, weight: Weight, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.into(), font(size, weight), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(rect.left(), rect.center().y - g.size().y / 2.0), g, color);
}

pub fn wrapped(ui: &mut Ui, s: &str, size: f32, color: Color32) -> Response {
    ui.add(Label::new(text(s, size, Weight::Regular, color).line_height(Some((size * 1.45).round()))).wrap())
}

fn type_colors(p: &Palette, ext: &str) -> (Color32, Color32) {
    match ext {
        "pdf" => (p.err, p.err_bg),
        "docx" | "odt" | "epub" | "md" | "adoc" | "asciidoc" | "markdown" | "txt" => (p.accent_text, p.accent_tint),
        "xlsx" | "xls" | "xlsm" | "xlsb" | "ods" | "csv" | "tsv" => (p.ok, p.ok_bg),
        "pptx" | "odp" => (p.slides, p.slides_bg),
        "html" | "htm" | "xhtml" => (p.neutral, p.neutral_bg),
        _ => (p.img, p.img_bg),
    }
}

pub fn badge(ui: &mut Ui, ext: &str, size: egui::Vec2) {
    let (fg, bg) = type_colors(pal(ui), ext);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 6, bg);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        ext.to_uppercase(),
        font(if size.x > 50.0 { 13.0 } else { 10.0 }, Weight::Bold),
        fg,
    );
}

/// Etiqueta ovalada de color con el tipo de `ext`.
pub fn pill(ui: &mut Ui, label: &str, ext: &str) {
    let (fg, bg) = type_colors(pal(ui), ext);
    Frame::new()
        .fill(bg)
        .corner_radius(12)
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| ui.add(Label::new(text(label, 11.0, Weight::Bold, fg)).extend()));
}

pub fn chip(ui: &mut Ui, status: Status, icon: Option<Icon>, label: &str) {
    let p = pal(ui);
    let (fg, bg) = match status {
        Status::Pending => (p.neutral, p.neutral_bg),
        Status::Queued | Status::Converting => (p.accent_text, p.accent_tint),
        Status::Done => (p.ok, p.ok_bg),
        Status::Error => (p.err, p.err_bg),
    };
    let galley = ui.painter().layout_no_wrap(label.into(), font(12.0, Weight::Semibold), fg);
    let lead = if icon.is_some() { 18.0 } else { 12.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + lead + 20.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 12, bg);
    let c = rect.left_center() + vec2(10.0, 0.0);
    match icon {
        Some(i) => i.paint(ui, c + vec2(6.0, 0.0), 12.0, fg),
        None => {
            let mut dot = fg;
            if status == Status::Converting {
                let t = ui.input(|i| i.time);
                dot = fg.gamma_multiply(0.65 + 0.35 * (t * std::f64::consts::TAU).cos() as f32);
                ui.ctx().request_repaint_after_secs(0.05);
            }
            ui.painter().circle_filled(c + vec2(3.0, 0.0), 3.0, dot);
        }
    }
    ui.painter().galley(pos2(c.x + lead, rect.center().y - galley.size().y / 2.0), galley, fg);
}

/// Barra de progreso; `None` = indeterminada.
pub fn progress(ui: &mut Ui, value: Option<f32>, label: &str) {
    let p = pal(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, label));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 3, p.accent_tint);
    let bar = match value {
        Some(v) => Rect::from_min_size(rect.min, vec2(rect.width() * v.clamp(0.02, 1.0), 6.0)),
        None => {
            ui.ctx().request_repaint_after_secs(0.03);
            let t = ui.input(|i| (i.time / 1.3).fract()) as f32;
            let t = t * t * (3.0 - 2.0 * t);
            let w = rect.width() * 0.35;
            Rect::from_min_size(rect.min + vec2(-w + t * (rect.width() + w), 0.0), vec2(w, 6.0))
        }
    };
    painter.rect_filled(bar, 3, p.accent_text);
}

/// Rectángulo redondeado con borde de guiones.
pub fn dashed(ui: &Ui, rect: Rect, radius: f32, fill: Color32, stroke: Stroke) {
    ui.painter().rect_filled(rect, CornerRadius::same(radius as u8), fill);
    let r = rect.shrink(stroke.width / 2.0);
    let mut path = Vec::new();
    for (i, c) in [
        pos2(r.right() - radius, r.top() + radius),
        pos2(r.right() - radius, r.bottom() - radius),
        pos2(r.left() + radius, r.bottom() - radius),
        pos2(r.left() + radius, r.top() + radius),
    ]
    .into_iter()
    .enumerate()
    {
        for k in 0..=6 {
            let a = (i as f32 - 1.0 + k as f32 / 6.0) * std::f32::consts::FRAC_PI_2;
            path.push(c + radius * vec2(a.cos(), a.sin()));
        }
    }
    path.push(path[0]);
    ui.painter().extend(Shape::dashed_line(&path, stroke, 5.0, 4.0));
}

/// Interfaz hija dentro de `rect`, sin mover el cursor de la actual.
pub fn within<R>(ui: &mut Ui, rect: Rect, salt: impl egui::AsIdSalt, layout: egui::Layout, add: impl FnOnce(&mut Ui) -> R) -> R {
    let mut child = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect).layout(layout));
    child.shrink_clip_rect(rect.expand(3.0));
    add(&mut child)
}

pub fn row() -> egui::Layout {
    egui::Layout::left_to_right(egui::Align::Center)
}

pub fn row_end() -> egui::Layout {
    egui::Layout::right_to_left(egui::Align::Center)
}

pub fn column() -> egui::Layout {
    egui::Layout::top_down(egui::Align::Min)
}
