//! The Windows side: the window, the file dialog, dropped files, the browser and text editor.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use csv_lite_api::Event;
use serde_json::Value;
use tauri::{AppHandle, DragDropEvent, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use csv_lite_table::{EXCEL_EXTENSIONS, TEXT_EXTENSIONS};
use tauri_plugin_dialog::DialogExt;

use crate::server::Desktop;
use crate::state::{State, View};

const WINDOW: &str = "main";

pub fn open_in_app(state: &State, paths: impl IntoIterator<Item = PathBuf>) {
    for path in paths {
        if path.is_file() {
            state.open(View::App, path, Value::Null);
        }
    }
}

pub fn focus(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn create_window(app: &AppHandle, url: &str, state: Arc<State>) -> Result<(), Box<dyn std::error::Error>> {
    // Set for automated checks, so no window appears over what you are doing.
    let hidden = std::env::var_os("CSV_LITE_HIDDEN").is_some();
    let window = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::External(url.parse()?))
        .title("CSV Lite")
        .inner_size(1280.0, 800.0)
        .min_inner_size(520.0, 320.0)
        .maximized(!hidden)
        .visible(!hidden)
        .focused(!hidden)
        .zoom_hotkeys_enabled(true)
        .on_document_title_changed(|window, title| {
            let _ = window.set_title(&title);
        })
        .build()?;
    window.on_window_event(move |event| {
        if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
            open_in_app(&state, paths.clone());
        }
    });
    Ok(())
}

fn browse(url: &str) {
    if let Err(error) = open::that(url) {
        eprintln!("Could not open the browser: {error}");
    }
}

pub struct Windows {
    pub app: AppHandle,
    pub state: Arc<State>,
    pub browser_url: String,
}

impl Desktop for Windows {
    fn pick_files(&self) {
        let state = self.state.clone();
        let all: Vec<&str> = TEXT_EXTENSIONS.iter().chain(&EXCEL_EXTENSIONS).copied().collect();
        self.app.dialog().file().add_filter("Tables", &all).add_filter("All files", &["*"]).pick_files(
            move |picked| {
                let paths = picked.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok());
                open_in_app(&state, paths);
            },
        );
    }

    /// Opens the browser page, unless one is already listening.
    fn show_in_browser(&self, file: String) {
        let (state, url) = (self.state.clone(), self.browser_url.clone());
        std::thread::spawn(move || {
            // Just after a restart, an open page needs a moment to reconnect.
            std::thread::sleep(Duration::from_millis(1200));
            if state.connected(View::Browser) {
                let text = format!("Added {file} to the page in your browser.");
                state.emit(View::App, Event::Notice { text });
            } else {
                browse(&url);
            }
        });
    }

    fn open_browser_page(&self) {
        browse(&self.browser_url);
    }

    fn open_as_text(&self, path: &Path) {
        // VS Code when it is installed, else Notepad.
        let code = std::env::var_os("LOCALAPPDATA")
            .map(|base| Path::new(&base).join("Programs/Microsoft VS Code/Code.exe"))
            .filter(|exe| exe.is_file())
            .unwrap_or_else(|| "notepad.exe".into());
        if let Err(error) = std::process::Command::new(code).arg(path).spawn() {
            eprintln!("Could not open as text: {error}");
        }
    }
}
