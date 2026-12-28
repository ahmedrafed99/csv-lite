//! The files shown as tabs, and noticing when one changes on disk.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use csv_lite_api::Tab;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Serialize, Deserialize)]
pub struct OpenFile {
    pub path: PathBuf,
    /// Changes when the file is opened again with a new viewer state.
    pub stamp: u64,
    /// Search, filters and sort to start from.
    #[serde(default)]
    pub state: Value,
}

/// FNV-1a: the same file gets the same id on every run.
fn id_of(path: &Path) -> String {
    let hash = path.to_string_lossy().to_lowercase().bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{hash:016x}")
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl OpenFile {
    pub fn id(&self) -> String {
        id_of(&self.path)
    }

    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    pub fn tab(&self) -> Tab {
        Tab { id: self.id(), name: self.name(), path: self.path.display().to_string(), stamp: self.stamp }
    }

    pub fn excel(&self) -> bool {
        csv_lite_table::is_excel(&self.name())
    }
}

/// Size and time of the last change.
pub type Version = (u64, SystemTime);

/// None while the file is missing.
pub fn version(path: &Path) -> Option<Version> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Add the file as a tab, or update its tab. Returns its id.
pub fn put(list: &mut Vec<OpenFile>, file: OpenFile) -> String {
    let id = file.id();
    match list.iter_mut().find(|f| f.id() == id) {
        Some(old) => *old = file,
        None => list.push(file),
    }
    id
}
