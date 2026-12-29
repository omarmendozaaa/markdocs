//! Una sola ventana: abrir Markdocs otra vez trae al frente la que ya hay.
//! Dos a la vez se pisarían la biblioteca.

use eframe::egui::{self, UserAttentionType, ViewportCommand};
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Instance {
    /// Se libera al cerrarse el proceso, aunque termine mal.
    _lock: Option<File>,
    knock: PathBuf,
}

/// `None` si ya hay otra ventana abierta, a la que se avisa.
pub fn claim(dir: &Path) -> Option<Instance> {
    let _ = std::fs::create_dir_all(dir);
    let knock = dir.join("focus");
    let lock = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("lock")).ok();
    if let Some(f) = &lock
        && matches!(f.try_lock(), Err(TryLockError::WouldBlock))
    {
        let _ = std::fs::write(&knock, "");
        return None;
    }
    let _ = std::fs::remove_file(&knock);
    Some(Instance { _lock: lock, knock })
}

impl Instance {
    pub fn watch(self, ctx: egui::Context) {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(400));
                if std::fs::remove_file(&self.knock).is_ok() {
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
                    ctx.request_repaint();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_one_at_a_time() {
        let d = tempfile::tempdir().unwrap();
        let first = super::claim(d.path()).unwrap();
        assert!(super::claim(d.path()).is_none());
        assert!(d.path().join("focus").exists());
        drop(first);
        assert!(super::claim(d.path()).is_some());
    }
}
