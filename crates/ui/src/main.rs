//! The interface, compiled to WebAssembly. One program for both pages: the tab bar
//! and the table inside each of its frames.

mod dom;
mod shell;
mod viewer;

use csv_lite_api::Page;
use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    match dom::page() {
        Page::Shell { app, source } => leptos::mount::mount_to_body(move || view! { <shell::Shell app source/> }),
        Page::Viewer { source, id, name, app, excel, stamp, state } => {
            let file = viewer::File { source, id, name, app, excel, stamp, state };
            leptos::mount::mount_to_body(move || view! { <viewer::Viewer file/> })
        }
    }
}
