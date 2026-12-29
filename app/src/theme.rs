//! Colores, fuentes y estilo base.

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, Stroke, Visuals};
use std::sync::Arc;

macro_rules! palette {
    ($($name:ident: $light:literal, $dark:literal;)*) => {
        pub struct Palette { $(pub $name: Color32,)* }
        static LIGHT: Palette = Palette { $($name: hex($light),)* };
        static DARK: Palette = Palette { $($name: hex($dark),)* };
    };
}

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

palette! {
    bg: 0xf3f4f6, 0x16181c;
    chrome: 0xeef0f3, 0x1b1d22;
    surface: 0xffffff, 0x1f2227;
    surface_2: 0xf7f8fa, 0x24272d;
    muted: 0xe6e9ed, 0x2a2e35;
    border: 0xe3e5e8, 0x2e3238;
    border_soft: 0xf0f1f3, 0x272a30;
    border_strong: 0xd5d8dd, 0x3d424b;
    segment: 0xffffff, 0x3d424b;
    text: 0x1b1d21, 0xe8eaed;
    text_2: 0x5b606a, 0xa3a9b3;
    text_3: 0x3f4650, 0xc5cad1;
    accent: 0x1f5fd1, 0x2f6fe0;
    accent_hover: 0x174aa6, 0x3f7df0;
    accent_text: 0x1f5fd1, 0x8ab4ff;
    accent_tint: 0xe8f0fd, 0x1d2f52;
    accent_soft: 0xf5f8fe, 0x1a2233;
    drop: 0x9db7e8, 0x3d5c99;
    selected: 0xdde6f6, 0x263653;
    hover: 0xe2e4e7, 0x2a2d33;
    ok: 0x18794e, 0x5fd39a;
    ok_bg: 0xe6f4ec, 0x16301f;
    err: 0xb42318, 0xff8f85;
    err_strong: 0x8e1b12, 0xffb4ad;
    err_bg: 0xfdecea, 0x3a1a17;
    err_border: 0xf3b8b1, 0x6b2c26;
    neutral: 0x4a5059, 0xb4bac4;
    neutral_bg: 0xeceef1, 0x2a2e35;
    slides: 0xb54708, 0xffb37a;
    slides_bg: 0xfef0e6, 0x3a2414;
    img: 0x6e3fc9, 0xc0a3ff;
    img_bg: 0xf1ebfd, 0x2a1f45;
}

pub fn pal(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode { &DARK } else { &LIGHT }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Weight {
    #[default]
    Regular,
    Semibold,
    Bold,
    Italic,
    Mono,
}

pub fn font(size: f32, weight: Weight) -> FontId {
    let family = match weight {
        Weight::Regular => FontFamily::Proportional,
        Weight::Semibold => FontFamily::Name("semibold".into()),
        Weight::Bold => FontFamily::Name("bold".into()),
        Weight::Italic => FontFamily::Name("italic".into()),
        Weight::Mono => FontFamily::Monospace,
    };
    FontId::new(size, family)
}

pub fn text(s: impl Into<String>, size: f32, weight: Weight, color: Color32) -> RichText {
    RichText::new(s).font(font(size, weight)).color(color)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // Lo que no tengan Inter o JetBrains Mono sale de las fuentes de egui y,
    // después, de las del sistema (chino, árabe…).
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mono_fallback = fonts.families[&FontFamily::Monospace].clone();
    for (family, name, data) in [
        (FontFamily::Proportional, "inter", include_bytes!("../assets/Inter-Regular.otf").as_slice()),
        (FontFamily::Name("semibold".into()), "inter-semibold", include_bytes!("../assets/Inter-SemiBold.otf")),
        (FontFamily::Name("bold".into()), "inter-bold", include_bytes!("../assets/Inter-Bold.otf")),
        (FontFamily::Name("italic".into()), "inter-italic", include_bytes!("../assets/Inter-Italic.otf")),
        (FontFamily::Monospace, "jetbrains-mono", include_bytes!("../assets/JetBrainsMono-Regular.ttf")),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
        let rest = if family == FontFamily::Monospace { &mono_fallback } else { &fallback };
        let chain = std::iter::once(name.to_owned()).chain(rest.iter().cloned()).collect();
        fonts.families.insert(family, chain);
    }
    ctx.set_fonts(fonts);
    for (theme, p) in [(egui::Theme::Light, &LIGHT), (egui::Theme::Dark, &DARK)] {
        let mut v = if theme == egui::Theme::Dark { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.surface;
        v.window_stroke = Stroke::new(1.0, p.border);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = p.surface;
        v.faint_bg_color = p.surface_2;
        v.hyperlink_color = p.accent_text;
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, p.accent_text);
        for w in
            [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open]
        {
            w.fg_stroke.color = p.text;
            w.corner_radius = CornerRadius::same(6);
        }
        v.widgets.noninteractive.bg_stroke.color = p.border;
        ctx.set_visuals_of(theme, v);
        ctx.style_mut_of(theme, |s| {
            s.spacing.item_spacing = egui::vec2(8.0, 0.0);
            s.spacing.menu_margin = egui::Margin::same(4);
            s.spacing.scroll.bar_width = 8.0;
            s.spacing.scroll.fade.strength = 0.0;
            s.interaction.selectable_labels = false;
            s.interaction.tooltip_delay = 0.4;
            s.text_styles.insert(egui::TextStyle::Body, font(14.0, Weight::Regular));
            s.text_styles.insert(egui::TextStyle::Button, font(13.0, Weight::Regular));
            s.text_styles.insert(egui::TextStyle::Small, font(12.0, Weight::Regular));
            s.text_styles.insert(egui::TextStyle::Monospace, font(13.0, Weight::Mono));
        });
    }
}
