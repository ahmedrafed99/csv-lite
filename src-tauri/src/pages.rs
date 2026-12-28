//! The two pages and the interface they load, all embedded in the program.
//! The interface is crates/ui, built to WebAssembly by tools/build.sh before this crate.

use csv_lite_api::{Page, Source, PAGE_ELEMENT};

use crate::files::OpenFile;
use crate::state::View;

pub const SCRIPT: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/ui-dist/app.js"));
pub const PROGRAM: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../target/ui-dist/app_bg.wasm"));

const VIEWER_CSS: &str = include_str!("../../crates/ui/assets/viewer.css");
const SHELL_CSS: &str = include_str!("../../crates/ui/assets/shell.css");
/// Starts the WebAssembly program.
const LOADER: &str = "<script type=\"module\">import init from './app.js'; init();</script>";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn document(title: &str, css: &str, page: &Page) -> String {
    // JSON that is safe inside a <script> element.
    let config = serde_json::to_string(page).unwrap_or_default().replace('<', "\\u003c");
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"UTF-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n<style>\n:root {{ color-scheme: dark; }}\n{css}</style>\n</head>\n\
         <body>\n<script type=\"application/json\" id=\"{PAGE_ELEMENT}\">{config}</script>\n{LOADER}\n</body>\n</html>",
        escape(title)
    )
}

/// The tab bar, with one frame per file.
pub fn shell(view: View) -> String {
    document("CSV Lite", SHELL_CSS, &Page::Shell { app: view == View::App, source: Source::Server })
}

/// The table of one file.
pub fn viewer(view: View, file: &OpenFile) -> String {
    let page = Page::Viewer {
        source: Source::Server,
        id: file.id(),
        name: file.name(),
        app: view == View::App,
        excel: file.excel(),
        stamp: file.stamp,
        state: file.state.clone(),
    };
    document(&file.name(), VIEWER_CSS, &page)
}
