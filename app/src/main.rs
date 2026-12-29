#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod app;
mod instance;
mod library;
mod mdview;
mod model;
mod pages;
mod picture;
mod preview;
mod queue;
#[cfg(test)]
mod tests;
mod theme;
mod ui;
mod util;
mod widgets;

use eframe::egui::{ViewportBuilder, vec2};
use std::path::PathBuf;

/// La misma carpeta que usaba la versión con Electron.
fn data_dir() -> PathBuf {
    match std::env::var_os("MARKDOCS_USER_DATA") {
        Some(d) => d.into(),
        None => dirs::config_dir().unwrap_or_else(|| ".".into()).join("Markdocs"),
    }
}

fn main() -> eframe::Result {
    let data = data_dir();
    let Some(instance) = instance::claim(&data) else { return Ok(()) };
    let output = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default().join("Markdocs");
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Markdocs")
            .with_app_id("io.github.omarmendozaaa.markdocs")
            .with_icon(icon)
            .with_inner_size(vec2(1440.0, 900.0))
            .with_min_inner_size(vec2(1040.0, 640.0))
            .with_drag_and_drop(true),
        centered: true,
        ..Default::default()
    };
    // winit todavía no recibe archivos arrastrados en Wayland: si hay XWayland
    // se usa, salvo que se pida lo contrario.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("MARKDOCS_WAYLAND").is_none() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        options.event_loop_builder = Some(Box::new(|b| {
            b.with_x11();
        }));
    }
    let run = eframe::run_native(
        "Markdocs",
        options,
        Box::new(move |cc| {
            instance.watch(cc.egui_ctx.clone());
            Ok(Box::new(app::App::new(&cc.egui_ctx, data, output)))
        }),
    );
    if let Err(e) = &run {
        // En Windows no hay consola: sin esto la app se cerraría sin explicar nada.
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Markdocs no pudo abrirse")
            .set_description(format!("No se pudo crear la ventana: {e}"))
            .show();
    }
    run
}
