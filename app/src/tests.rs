//! Pruebas de la interfaz completa, sin ventana. Con `MARKDOCS_SHOTS=<dir>`
//! guardan además capturas (necesita una GPU o un Vulkan por software).

use crate::app::App;
use crate::model::{Status, Theme};
use crate::preview::Output;
use eframe::egui::{Key, accesskit::Role, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Ui = Harness<'static, App>;

fn open(dir: &Path, width: f32, height: f32) -> Ui {
    let dir = dir.to_owned();
    let mut b = Harness::builder().with_size(vec2(width, height)).with_max_steps(12);
    if std::env::var_os("MARKDOCS_SHOTS").is_some() {
        b = b.with_pixels_per_point(1.5).wgpu();
    }
    let mut h = b.build_eframe(move |cc| App::new(&cc.egui_ctx, dir.join("datos"), dir.join("salida")));
    h.run_steps(2);
    let theme = &mut h.state_mut().lib.data.settings.theme;
    if *theme == Theme::System {
        *theme = Theme::Light;
    }
    h.run_steps(3);
    h
}

fn until(h: &mut Ui, what: &str, ok: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !ok(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(90), "tiempo agotado: {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(4);
}

fn shot(h: &mut Ui, name: &str) {
    if let Some(dir) = std::env::var_os("MARKDOCS_SHOTS") {
        // Da tiempo a imágenes y páginas, que llegan de otros hilos.
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(20));
            h.step();
        }
        h.render().unwrap().save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
    }
}

fn click(h: &mut Ui, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures")
}

fn add(h: &mut Ui, paths: Vec<PathBuf>) {
    let n = h.state().lib.data.files.len();
    let folder = h.state().folder_id().map(str::to_owned);
    let ctx = h.ctx.clone();
    h.state().add_paths(&ctx, paths, folder);
    until(h, "agregar", |a| a.lib.data.files.len() > n);
}

/// Copia de los documentos de prueba, para no escribir junto a los originales.
fn docs(dir: &Path) -> PathBuf {
    let to = dir.join("Informes");
    std::fs::create_dir_all(to.join("2025")).unwrap();
    for (i, f) in std::fs::read_dir(fixtures()).unwrap().flatten().enumerate() {
        let sub = if i % 5 == 0 { to.join("2025") } else { to.clone() };
        std::fs::copy(f.path(), sub.join(f.file_name())).unwrap();
    }
    to
}

#[test]
fn from_welcome_to_markdown() {
    let d = tempfile::tempdir().unwrap();
    let mut h = open(d.path(), 1440.0, 900.0);
    h.get_by_label("Conversión rápida");
    shot(&mut h, "1-bienvenida");

    let docs = docs(d.path());
    add(&mut h, vec![docs]);
    h.get_by_label("Mis carpetas  ›");
    assert_eq!(h.state().lib.data.folders[0].name, "Informes");
    shot(&mut h, "2-carpeta");

    let total = h.state().lib.data.files.len();
    click(&mut h, &format!("Convertir carpeta ({total})"));
    until(&mut h, "progreso", |a| a.lib.data.files.iter().filter(|f| f.status == Status::Done).count() > 3);
    shot(&mut h, "3-convirtiendo");
    until(&mut h, "convertir", |a| a.lib.data.files.iter().all(|f| !f.status.busy()));
    for f in &h.state().lib.data.files {
        assert_eq!(f.status, Status::Done, "{}: {:?}", f.name, f.error);
        assert!(f.output_path.as_ref().unwrap().starts_with(d.path().join("salida/Informes")));
        assert!(f.output_path.as_ref().unwrap().is_file());
    }
    shot(&mut h, "4-terminado");
    click(&mut h, "Limpiar terminados");
    assert!(h.state().tracked.is_empty());

    // Cada documento se abre y se dibuja en ambos modos.
    let ids: Vec<(String, String)> = h.state().lib.data.files.iter().map(|f| (f.id.clone(), f.name.clone())).collect();
    for (id, name) in ids {
        let ctx = h.ctx.clone();
        h.state_mut().apply(crate::app::Action::Preview(id), &ctx, None);
        until(&mut h, "abrir", |a| matches!(a.preview.as_ref().unwrap().output, Output::Ready(_)));
        shot(&mut h, &format!("doc-{name}"));
        click(&mut h, "Código");
        shot(&mut h, &format!("doc-{name}-codigo"));
        click(&mut h, "Copiar Markdown");
        h.get_by_label("Copiado");
        h.key_press(Key::Escape);
        h.run_steps(4);
        assert!(h.state().preview.is_none());
    }
}

#[test]
fn folders_and_selection() {
    let d = tempfile::tempdir().unwrap();
    for n in ["a.csv", "b.csv", "c.csv"] {
        std::fs::write(d.path().join(n), "x,y\n1,2\n").unwrap();
    }
    let mut h = open(d.path(), 1100.0, 700.0);
    click(&mut h, "Crear carpeta de proyecto");
    h.get_by_role(Role::TextInput).type_text("Facturas");
    h.run_steps(3);
    shot(&mut h, "5-nueva-carpeta");
    h.key_press(Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().lib.data.folders[0].name, "Facturas");
    assert!(h.state().dialog.is_none());

    add(&mut h, ["a.csv", "b.csv", "c.csv"].map(|n| d.path().join(n)).to_vec());
    click(&mut h, "Seleccionar b.csv");
    h.get_by_label("Convertir 1").click();
    until(&mut h, "convertir", |a| a.lib.data.files.iter().any(|f| f.status == Status::Done));
    let done: Vec<&str> = h.state().lib.data.files.iter().filter(|f| f.status == Status::Done).map(|f| f.name.as_str()).collect();
    assert_eq!(done, ["b.csv"]);
    shot(&mut h, "6-estrecha");

    click(&mut h, "Quitar");
    assert_eq!(h.state().lib.data.files.len(), 2);
    assert!(d.path().join("b.csv").exists());

    // Buscar limita también lo que se selecciona.
    h.get_by_role(Role::TextInput).focus();
    h.run_steps(2);
    h.get_by_role(Role::TextInput).type_text("C.C");
    h.run_steps(3);
    click(&mut h, "Seleccionar todo");
    assert_eq!(h.state().picked.len(), 1);

    let lib = h.into_state();
    drop(lib);
}

#[test]
fn settings_and_delete() {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(d.path().join("a.csv"), "x,y\n1,2\n").unwrap();
    std::fs::create_dir_all(d.path().join("datos/engine/venv")).unwrap();
    let mut h = open(d.path(), 1440.0, 900.0);
    add(&mut h, vec![d.path().join("a.csv")]);
    click(&mut h, "Ajustes");
    click(&mut h, "Oscuro");
    shot(&mut h, "7-ajustes-oscuro");
    click(&mut h, "Eliminar motor antiguo");
    until(&mut h, "motor", |a| a.old_engine.is_none() && !a.removing_engine);
    assert!(!d.path().join("datos/engine").exists());
    click(&mut h, "Listo");
    shot(&mut h, "8-oscuro");
    click(&mut h, "OCR en páginas escaneadas");
    assert!(!h.state().lib.data.settings.options.ocr);

    // El menú de la carpeta aparece al pasar por encima.
    h.get_by_role_and_label(Role::Button, "Conversión rápida").hover();
    h.run_steps(4);
    click(&mut h, "Opciones de Conversión rápida");
    shot(&mut h, "9-menu");
    click(&mut h, "Quitar carpeta");
    shot(&mut h, "10-quitar");
    click(&mut h, "Quitar carpeta");
    assert!(h.state().lib.data.folders.is_empty());
    h.get_by_label("Elegir archivos…");

    // Los cambios quedan guardados.
    std::thread::sleep(Duration::from_millis(350));
    h.step();
    let again = open(d.path(), 1440.0, 900.0);
    assert_eq!(again.state().lib.data.settings.theme, Theme::Dark);
    assert!(!again.state().lib.data.settings.options.ocr);
}

#[test]
fn errors_are_shown_and_can_be_retried() {
    let d = tempfile::tempdir().unwrap();
    let bad = d.path().join("roto.docx");
    std::fs::write(&bad, "esto no es un docx").unwrap();
    let mut h = open(d.path(), 1440.0, 900.0);
    add(&mut h, vec![bad.clone()]);
    click(&mut h, "Convertir carpeta (1)");
    until(&mut h, "fallar", |a| a.lib.data.files[0].status == Status::Error);
    shot(&mut h, "11-error");
    std::fs::copy(fixtures().join("manual.docx"), &bad).unwrap();
    click(&mut h, "Reintentar");
    until(&mut h, "reintentar", |a| a.lib.data.files[0].status == Status::Done);
}
