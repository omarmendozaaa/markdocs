//! Datos persistentes. El JSON es el mismo que usaban las versiones con
//! Electron, así que la biblioteca existente se conserva al actualizar.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Pending,
    Queued,
    Converting,
    Done,
    Error,
}

impl Status {
    pub fn busy(self) -> bool {
        matches!(self, Status::Queued | Status::Converting)
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Pending => "Pendiente",
            Status::Queued => "En cola",
            Status::Converting => "Convirtiendo",
            Status::Done => "Convertido",
            Status::Error => "Error",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibFile {
    pub id: String,
    pub folder_id: String,
    pub path: PathBuf,
    pub name: String,
    pub ext: String,
    pub size: u64,
    /// Milisegundos desde 1970; JavaScript los guardaba con decimales.
    pub mtime: f64,
    /// Subcarpeta dentro de la carpeta, al importar un árbol.
    pub rel_dir: PathBuf,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_path: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tables: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    pub added_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub converted_at: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// Destino de los `.md`; `None` = junto a cada original.
    pub output_dir: Option<PathBuf>,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Images {
    #[default]
    Referenced,
    Embedded,
    Placeholder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub ocr: bool,
    pub tables: bool,
    pub images: Images,
}

impl Default for Options {
    fn default() -> Self {
        Options { ocr: true, tables: true, images: Images::Referenced }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub output_root: PathBuf,
    pub theme: Theme,
    pub options: Options,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub version: u32,
    pub folders: Vec<Folder>,
    pub files: Vec<LibFile>,
    pub settings: Settings,
}
