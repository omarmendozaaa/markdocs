//! Estado de la aplicación. La interfaz (`ui`) solo lo lee y emite acciones;
//! aquí se aplican.

use crate::library::{Found, Library, gather};
use crate::model::{Options, Status, Theme};
use crate::preview::Preview;
use crate::queue::Queue;
use crate::util;
use eframe::egui::{self, ThemePreference};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Clone, PartialEq, Eq)]
pub enum View {
    Recent,
    Done,
    Folder(String),
}

pub enum Dialog {
    New(String),
    Rename(String, String),
    Delete(String),
    Settings,
}

pub enum Action {
    View(View),
    AddFiles,
    ImportFolder,
    Open(Dialog),
    CloseDialog,
    CreateFolder(String),
    RenameFolder(String, String),
    DeleteFolder(String),
    PickFolderOutput(String),
    OutputBeside(String),
    PickOutputRoot,
    Options(Options),
    Theme(Theme),
    Move(Vec<String>, String),
    Remove(Vec<String>),
    Convert(Vec<String>),
    Cancel(Vec<String>),
    Preview(String),
    ClosePreview,
    ClearFinished,
    Reveal(PathBuf),
    OpenPath(PathBuf),
    RemoveOldEngine,
}

/// Respuestas que llegan de otros hilos (diálogos del sistema, lectura de carpetas).
enum Reply {
    Add(Vec<Found>, Option<String>),
    FolderOutput(String, PathBuf),
    OutputRoot(PathBuf),
    OldEngineGone,
}

/// Lista visible, recalculada solo cuando cambia algo que la afecta.
#[derive(Default)]
pub struct Listing {
    key: Option<(u64, View, String)>,
    pub rows: Vec<usize>,
    pub counts: HashMap<String, usize>,
    pub done: usize,
}

pub struct App {
    pub lib: Library,
    pub queue: Queue,
    pub view: View,
    pub preview: Option<Preview>,
    pub dialog: Option<Dialog>,
    /// Lo que entró en la cola en esta sesión, para el panel derecho.
    pub tracked: Vec<String>,
    pub query: String,
    pub picked: HashSet<String>,
    pub listing: Listing,
    /// Motor en Python de la versión con Electron, si sigue en el disco.
    pub old_engine: Option<PathBuf>,
    pub removing_engine: bool,
    replies: Receiver<Reply>,
    reply: Sender<Reply>,
    theme: Option<Theme>,
    data_dir: PathBuf,
}

/// La instalación de la versión anterior, solo si es reconocible como tal.
fn old_engine(data_dir: &Path) -> Option<PathBuf> {
    let dir = data_dir.join("engine");
    (dir.join("engine.json").is_file() || dir.join("venv").is_dir()).then_some(dir)
}

impl App {
    pub fn new(ctx: &egui::Context, data_dir: PathBuf, output_root: PathBuf) -> App {
        egui_extras::install_image_loaders(ctx);
        crate::theme::install(ctx);
        let lib = Library::load(data_dir.join("library.json"), output_root);
        let (reply, replies) = channel();
        App {
            view: lib.data.folders.first().map_or(View::Recent, |f| View::Folder(f.id.clone())),
            queue: Queue::new(ctx.clone()),
            lib,
            preview: None,
            dialog: None,
            tracked: Vec::new(),
            query: String::new(),
            picked: HashSet::new(),
            listing: Listing::default(),
            old_engine: old_engine(&data_dir),
            removing_engine: false,
            replies,
            reply,
            theme: None,
            data_dir,
        }
    }

    pub fn folder_id(&self) -> Option<&str> {
        match &self.view {
            View::Folder(id) => Some(id),
            _ => None,
        }
    }

    fn show(&mut self, view: View) {
        if self.view != view {
            self.query.clear();
            self.picked.clear();
        }
        self.view = view;
        self.preview = None;
    }

    /// Lee `paths` fuera del hilo de la interfaz y los añade.
    pub fn add_paths(&self, ctx: &egui::Context, paths: Vec<PathBuf>, folder: Option<String>) {
        let (tx, ctx) = (self.reply.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Reply::Add(gather(&paths), folder));
            ctx.request_repaint();
        });
    }

    /// Abre un diálogo del sistema. Se crea en el hilo principal, como exige
    /// macOS, y se espera en otro.
    fn ask<F>(&self, ctx: &egui::Context, dialog: F, done: impl FnOnce(F::Output) -> Option<Reply> + Send + 'static)
    where
        F: Future + Send + 'static,
    {
        let (tx, ctx) = (self.reply.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(r) = done(pollster::block_on(dialog)) {
                let _ = tx.send(r);
                ctx.request_repaint();
            }
        });
    }

    fn receive(&mut self) {
        while let Ok(r) = self.replies.try_recv() {
            match r {
                Reply::Add(found, folder) => {
                    if let Some(id) = self.lib.add(found, folder.as_deref()) {
                        self.show(View::Folder(id));
                    }
                }
                Reply::FolderOutput(id, dir) => {
                    if let Some(f) = self.lib.folder_mut(&id) {
                        f.output_dir = Some(dir);
                    }
                }
                Reply::OutputRoot(dir) => {
                    self.lib.data.settings.output_root = dir;
                    self.lib.touch();
                }
                Reply::OldEngineGone => {
                    self.removing_engine = false;
                    self.old_engine = old_engine(&self.data_dir);
                }
            }
        }
    }

    pub fn apply(&mut self, action: Action, ctx: &egui::Context, frame: Option<&eframe::Frame>) {
        let dialog = || {
            let d = rfd::AsyncFileDialog::new();
            match frame {
                Some(f) => d.set_parent(f),
                None => d,
            }
        };
        match action {
            Action::View(v) => self.show(v),
            Action::AddFiles => {
                let folder = self.folder_id().map(str::to_owned);
                let pick =
                    dialog().set_title("Agregar archivos").add_filter("Documentos", markdocs_engine::SUPPORTED_EXTENSIONS).pick_files();
                self.ask(ctx, pick, |files| {
                    let paths: Vec<PathBuf> = files?.iter().map(|f| f.path().to_owned()).collect();
                    Some(Reply::Add(gather(&paths), folder))
                });
            }
            Action::ImportFolder => {
                let pick = dialog().set_title("Importar carpeta").pick_folder();
                self.ask(ctx, pick, |d| Some(Reply::Add(gather(&[d?.path().to_owned()]), None)));
            }
            Action::PickFolderOutput(id) => {
                let mut d = dialog().set_title("Guardar los .md en");
                if let Some(dir) = self.lib.folder(&id).and_then(|f| f.output_dir.as_ref()).filter(|d| d.is_dir()) {
                    d = d.set_directory(dir);
                }
                self.ask(ctx, d.pick_folder(), |d| Some(Reply::FolderOutput(id, d?.path().to_owned())));
            }
            Action::PickOutputRoot => {
                let pick = dialog().set_title("Carpeta de salida").pick_folder();
                self.ask(ctx, pick, |d| Some(Reply::OutputRoot(d?.path().to_owned())));
            }
            Action::OutputBeside(id) => {
                if let Some(f) = self.lib.folder_mut(&id) {
                    f.output_dir = None;
                }
            }
            Action::Open(d) => self.dialog = Some(d),
            Action::CloseDialog => self.dialog = None,
            Action::CreateFolder(name) => {
                self.dialog = None;
                let id = self.lib.create_folder(&name, false);
                self.show(View::Folder(id));
            }
            Action::RenameFolder(id, name) => {
                self.dialog = None;
                if let Some(f) = self.lib.folder_mut(&id) {
                    f.name = name;
                }
            }
            Action::DeleteFolder(id) => {
                self.dialog = None;
                let files: Vec<String> = self.lib.data.files.iter().filter(|f| f.folder_id == id).map(|f| f.id.clone()).collect();
                self.queue.cancel(&files, &mut self.lib);
                self.lib.delete_folder(&id);
            }
            Action::Options(o) => {
                self.lib.data.settings.options = o;
                self.lib.touch();
            }
            Action::Theme(t) => {
                self.lib.data.settings.theme = t;
                self.lib.touch();
            }
            Action::Move(ids, folder) => {
                self.lib.move_files(&ids, &folder);
                self.picked.clear();
            }
            Action::Remove(ids) => {
                self.queue.cancel(&ids, &mut self.lib);
                self.lib.remove_files(&ids);
                self.picked.clear();
            }
            Action::Convert(ids) => {
                self.queue.enqueue(&ids, &mut self.lib);
                for id in ids {
                    // Reconvertir algo lo lleva de nuevo al final de la lista.
                    self.tracked.retain(|t| *t != id);
                    self.tracked.push(id);
                }
            }
            Action::Cancel(ids) => self.queue.cancel(&ids, &mut self.lib),
            Action::Preview(id) => {
                if let Some(f) = self.lib.file(&id) {
                    self.preview = Some(Preview::open(ctx, f));
                }
            }
            Action::ClosePreview => self.preview = None,
            Action::ClearFinished => {
                let lib = &self.lib;
                self.tracked.retain(|id| lib.file(id).is_some_and(|f| f.status.busy()));
            }
            Action::Reveal(p) => util::reveal(&p),
            Action::OpenPath(p) => util::open(&p),
            Action::RemoveOldEngine => {
                if let Some(dir) = self.old_engine.clone() {
                    self.removing_engine = true;
                    self.ask(ctx, std::future::ready(()), move |()| {
                        let _ = std::fs::remove_dir_all(dir);
                        Some(Reply::OldEngineGone)
                    });
                }
            }
        }
    }

    fn refresh_listing(&mut self) {
        let valid = self.folder_id().is_none_or(|id| self.lib.folder(id).is_some());
        if !valid {
            self.view = self.lib.data.folders.first().map_or(View::Recent, |f| View::Folder(f.id.clone()));
        }
        let key = (self.lib.revision, self.view.clone(), util::sort_key(self.query.trim()));
        if self.listing.key.as_ref() == Some(&key) {
            return;
        }
        let files = &self.lib.data.files;
        let mut rows: Vec<usize> = (0..files.len()).collect();
        match &self.view {
            View::Folder(id) => {
                rows.retain(|&i| files[i].folder_id == *id);
                rows.sort_by_cached_key(|&i| (util::sort_key(&files[i].rel_dir.to_string_lossy()), util::sort_key(&files[i].name)));
            }
            View::Done => {
                rows.retain(|&i| files[i].status == Status::Done);
                rows.sort_by_key(|&i| std::cmp::Reverse(files[i].converted_at));
            }
            View::Recent => {
                rows.sort_by_key(|&i| std::cmp::Reverse(files[i].converted_at.unwrap_or(0).max(files[i].added_at)));
                rows.truncate(50);
            }
        }
        rows.retain(|&i| util::sort_key(&files[i].name).contains(&key.2));
        self.listing.counts.clear();
        for f in files {
            *self.listing.counts.entry(f.folder_id.clone()).or_default() += 1;
        }
        self.listing.done = files.iter().filter(|f| f.status == Status::Done).count();
        self.tracked.retain(|id| files.iter().any(|f| f.id == *id));
        self.listing.rows = rows;
        self.listing.key = Some(key);
    }

    pub fn frame(&mut self, ui: &mut egui::Ui, frame: Option<&eframe::Frame>) {
        let ctx = ui.ctx().clone();
        self.receive();
        self.queue.pump(&mut self.lib);
        if self.lib.autosave() {
            ctx.request_repaint_after_secs(0.35);
        }
        let theme = self.lib.data.settings.theme;
        if self.theme != Some(theme) {
            self.theme = Some(theme);
            ctx.set_theme(match theme {
                Theme::System => ThemePreference::System,
                Theme::Light => ThemePreference::Light,
                Theme::Dark => ThemePreference::Dark,
            });
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        if !dropped.is_empty() {
            self.add_paths(&ctx, dropped, self.folder_id().map(str::to_owned));
        }
        self.refresh_listing();
        // El visor sigue a su archivo: se recarga al reconvertirlo y se cierra
        // si deja de existir.
        if let Some(p) = &self.preview {
            match self.lib.file(&p.id) {
                None => self.preview = None,
                Some(f) if f.converted_at != p.converted_at => {
                    let f = f.clone();
                    if let Some(p) = &mut self.preview {
                        p.reload(&ctx, &f);
                    }
                }
                _ => {}
            }
        }
        for a in crate::ui::root(self, ui) {
            self.apply(a, &ctx, frame);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.frame(ui, Some(frame));
        if std::env::var_os("MARKDOCS_SMOKE").is_some() {
            // Comprobación automática del paquete: dibujar un poco y salir.
            ui.ctx().request_repaint();
            if ui.ctx().cumulative_frame_nr() > 30 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn on_exit(&mut self) {
        self.lib.flush();
    }
}
