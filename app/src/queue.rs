//! Cola de conversión: un documento cada vez, en un hilo aparte.

use crate::library::{Library, now_ms};
use crate::model::{Images, Options, Status};
use eframe::egui;
use markdocs_engine::{CancelToken, Error, ImageMode, Outcome, Progress, convert};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

enum Event {
    Progress(Progress),
    Finished(Result<Outcome, Error>, u64),
}

struct Running {
    id: String,
    output: std::path::PathBuf,
    token: CancelToken,
    /// Canal propio de este trabajo: lo que envíe uno ya cancelado se pierde.
    events: Receiver<Event>,
    progress: Progress,
}

pub struct Queue {
    waiting: VecDeque<String>,
    running: Option<Running>,
    ctx: egui::Context,
}

impl Queue {
    pub fn new(ctx: egui::Context) -> Queue {
        Queue { waiting: VecDeque::new(), running: None, ctx }
    }

    pub fn progress(&self, id: &str) -> Option<Progress> {
        self.running.as_ref().filter(|r| r.id == id).map(|r| r.progress)
    }

    pub fn enqueue(&mut self, ids: &[String], lib: &mut Library) {
        for id in ids {
            let Some(f) = lib.file_mut(id).filter(|f| !f.status.busy()) else { continue };
            f.status = Status::Queued;
            f.error = None;
            self.waiting.push_back(id.clone());
        }
        self.pump(lib);
    }

    pub fn cancel(&mut self, ids: &[String], lib: &mut Library) {
        self.waiting.retain(|w| !ids.contains(w));
        // El hilo se detiene solo en el siguiente punto de control; la cola no
        // espera por él.
        if let Some(r) = self.running.take_if(|r| ids.contains(&r.id)) {
            r.token.cancel();
        }
        for id in ids {
            if let Some(f) = lib.file_mut(id).filter(|f| f.status.busy()) {
                f.status = if f.output_path.is_some() { Status::Done } else { Status::Pending };
            }
        }
        self.pump(lib);
    }

    /// Aplica los avances recibidos y arranca el siguiente trabajo.
    pub fn pump(&mut self, lib: &mut Library) {
        while let Some(r) = &mut self.running {
            let (result, ms) = match r.events.try_recv() {
                Ok(Event::Progress(p)) => {
                    r.progress = p;
                    continue;
                }
                Ok(Event::Finished(result, ms)) => (result, ms),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => (Err(Error::Internal("el motor se detuvo".into())), 0),
            };
            let output = std::mem::take(&mut r.output);
            if let Some(f) = lib.file_mut(&r.id) {
                match result {
                    Ok(o) => {
                        f.status = Status::Done;
                        f.output_path = Some(output);
                        f.pages = Some(o.pages);
                        f.tables = Some(o.tables);
                        f.duration_ms = Some(ms);
                        f.converted_at = Some(now_ms());
                    }
                    Err(e) => {
                        f.status = Status::Error;
                        f.error = Some(e.to_string());
                    }
                }
            }
            self.running = None;
        }
        while self.running.is_none()
            && let Some(id) = self.waiting.pop_front()
        {
            let opts = lib.data.settings.options.clone();
            let Some(f) = lib.file(&id) else { continue };
            self.running = Some(start(id.clone(), f.path.clone(), lib.output_path(f), &opts, self.ctx.clone()));
            if let Some(f) = lib.file_mut(&id) {
                f.status = Status::Converting;
            }
        }
    }
}

fn start(id: String, input: std::path::PathBuf, output: std::path::PathBuf, opts: &Options, ctx: egui::Context) -> Running {
    let (tx, events): (Sender<Event>, _) = channel();
    let token = CancelToken::default();
    let opts = markdocs_engine::Options {
        ocr: opts.ocr,
        tables: opts.tables,
        images: match opts.images {
            Images::Referenced => ImageMode::Referenced,
            Images::Embedded => ImageMode::Embedded,
            Images::Placeholder => ImageMode::Placeholder,
        },
    };
    let job = Running { id, output: output.clone(), token: token.clone(), events, progress: Progress::Loading };
    std::thread::spawn(move || {
        let started = Instant::now();
        let shared = std::sync::Mutex::new(tx.clone());
        let result = convert(&input, &output, &opts, &token, &|p| {
            if let Ok(tx) = shared.lock() {
                let _ = tx.send(Event::Progress(p));
            }
            ctx.request_repaint();
        });
        let _ = tx.send(Event::Finished(result, started.elapsed().as_millis() as u64));
        ctx.request_repaint();
    });
    job
}
