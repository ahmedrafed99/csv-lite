//! What the server and the pages send each other.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The `<script type="application/json">` element that tells a page what it is.
pub const PAGE_ELEMENT: &str = "page";

/// Where a page runs, which decides how it gets its files.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The desktop app's server, which sends rows.
    Server,
    /// The VS Code extension's browser page, which sends the file itself.
    Files,
    /// A VS Code editor tab, which talks in messages.
    Editor,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "page", rename_all = "lowercase")]
pub enum Page {
    /// The tab bar. `app` is true in the app window, false in your browser.
    Shell { app: bool, source: Source },
    /// The table of one file. `app` shows "Open in browser" and "Open as text".
    Viewer { source: Source, id: String, name: String, app: bool, excel: bool, stamp: u64, state: Value },
}

/// Search, filters, sort, columns and scroll position of one table.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct ViewState {
    pub q: String,
    /// "Match all words".
    pub all: bool,
    /// "Spaces count".
    pub spaces: bool,
    /// Column filters, by the file's column number.
    pub f: BTreeMap<usize, String>,
    /// Display order of the columns.
    pub order: Vec<usize>,
    pub hidden: Vec<usize>,
    /// The sorted column, and 1 (ascending) or -1.
    pub col: Option<usize>,
    pub dir: i8,
    pub top: f64,
    pub left: f64,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            q: String::new(),
            all: true,
            spaces: false,
            f: BTreeMap::new(),
            order: Vec::new(),
            hidden: Vec::new(),
            col: None,
            dir: 1,
            top: 0.0,
            left: 0.0,
        }
    }
}

impl ViewState {
    /// The columns on screen, in display order.
    pub fn shown(&self) -> Vec<usize> {
        let hidden: BTreeSet<_> = self.hidden.iter().collect();
        self.order.iter().copied().filter(|c| !hidden.contains(c)).collect()
    }
}

/// The rows of a file (the first is the header) with the saved layout.
#[derive(Serialize, Deserialize)]
pub struct Loaded {
    pub sheets: Vec<String>,
    pub sheet: usize,
    pub rows: Vec<Vec<String>>,
    #[serde(flatten)]
    pub layout: SavedLayout,
}

/// What is remembered about how tables are laid out.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedLayout {
    /// Column order and hidden columns, keyed by the header row.
    pub orders: BTreeMap<String, Vec<usize>>,
    pub hidden: BTreeMap<String, Vec<usize>>,
    /// "Don't clip cells".
    pub fit: bool,
}

/// A change to the saved layout.
#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Layout {
    Order { key: String, order: Option<Vec<usize>> },
    Hidden { key: String, hidden: Option<Vec<usize>> },
    Fit { on: bool },
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Tab {
    pub id: String,
    pub name: String,
    pub path: String,
    /// Changes when the file is opened again with a new viewer state.
    pub stamp: u64,
}

/// What the server pushes to a tab bar.
#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Event {
    Files { files: Vec<Tab>, focus: Option<String> },
    Changed { id: String },
    Notice { text: String },
}

/// Messages between the tab bar and a file's frame.
pub mod frame {
    /// To a frame: read the file again.
    pub const RELOAD: &str = "reload";
    /// From a frame: `shortcut:<key>:<shift 0|1>`, pressed with Ctrl.
    pub const SHORTCUT: &str = "shortcut:";
}
