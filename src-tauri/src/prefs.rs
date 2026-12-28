//! What is remembered between runs, kept in one JSON file.

use std::collections::BTreeMap;
use std::path::PathBuf;

use csv_lite_api::Layout;
use serde::{Deserialize, Serialize};

use crate::files::OpenFile;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Data {
    pub token: String,
    pub port: u16,
    /// Column order and hidden columns, keyed by the file's header row.
    pub orders: BTreeMap<String, Vec<usize>>,
    pub hidden: BTreeMap<String, Vec<usize>>,
    /// "Don't clip cells", for every file.
    pub fit: bool,
    /// The tabs of the browser page, so an open page works again after a restart.
    pub browser: Vec<OpenFile>,
}

pub struct Prefs {
    path: PathBuf,
    pub data: Data,
}

impl Prefs {
    pub fn load(path: PathBuf) -> Self {
        let data = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { path, data }
    }

    pub fn save(&self) {
        let Ok(bytes) = serde_json::to_vec(&self.data) else { return };
        if let Some(folder) = self.path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Err(error) = std::fs::write(&self.path, bytes) {
            eprintln!("Could not save settings: {error}");
        }
    }

    pub fn set_layout(&mut self, change: Layout) {
        let (store, key, value) = match change {
            Layout::Order { key, order } => (&mut self.data.orders, key, order),
            Layout::Hidden { key, hidden } => (&mut self.data.hidden, key, hidden),
            Layout::Fit { on } => {
                self.data.fit = on;
                return self.save();
            }
        };
        match value {
            Some(value) => store.insert(key, value),
            None => store.remove(&key),
        };
        self.save();
    }
}
