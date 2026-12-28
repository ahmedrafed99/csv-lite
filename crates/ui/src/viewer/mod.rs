//! The table of one file.

mod header;
mod host;
mod measure;
mod model;
mod popups;
mod rows;
mod toolbar;

use std::collections::BTreeSet;

use csv_lite_api::{frame, Source};
use leptos::prelude::*;
use serde_json::Value;
use web_sys::{Event, KeyboardEvent, MessageEvent, Node, PointerEvent};
use wasm_bindgen::{JsCast, JsValue};

use crate::dom;
use model::Model;

pub struct File {
    pub source: Source,
    pub id: String,
    pub name: String,
    pub app: bool,
    pub excel: bool,
    pub stamp: u64,
    /// Search, filters and sort to start from.
    pub state: Value,
}

/// Keys and window events that concern the whole table.
fn listen(model: Model, search: NodeRef<leptos::html::Input>) {
    let window = dom::window();
    // Only the desktop app's tab bar takes these shortcuts.
    let app = model.file.with_value(|f| f.app && f.source == Source::Server);

    dom::listen(&window, "keydown", false, move |e: KeyboardEvent| {
        let key = e.key().to_lowercase();
        let command = e.ctrl_key() || e.meta_key();
        if app && e.ctrl_key() && ["o", "w", "tab"].contains(&key.as_str()) {
            // The tab bar outside this frame handles these.
            e.prevent_default();
            let message = format!("{}{key}:{}", frame::SHORTCUT, u8::from(e.shift_key()));
            if let Ok(Some(parent)) = dom::window().parent() {
                let _ = parent.post_message(&JsValue::from_str(&message), &dom::origin());
            }
        } else if command && key == "f" {
            e.prevent_default();
            if let Some(search) = search.get_untracked() {
                search.select();
            }
        } else if command && key == "c" && dom::text_selection().is_empty() && !dom::typing() {
            if let Some((r, c)) = model.selected.get_untracked() {
                model.copy(&model.value(r, c));
            }
        } else if key == "escape" {
            let menu_closed = matches!(model.popup.get_untracked(), popups::Popup::None);
            if menu_closed && !dom::typing() && !model.chosen.with_untracked(BTreeSet::is_empty) {
                model.chosen.update(BTreeSet::clear);
            }
            popups::close_menu(model);
            model.help.set(false);
        }
    });

    dom::listen(&window, "pointerdown", true, move |e: PointerEvent| {
        let inside = dom::element("menu")
            .is_some_and(|menu| e.target().is_some_and(|t| menu.contains(Some(t.unchecked_ref::<Node>()))));
        if !inside {
            popups::close_menu(model);
        }
    });
    dom::listen(&window, "blur", false, move |_: Event| popups::close_menu(model));
    dom::listen(&window, "resize", false, move |_: Event| {
        popups::close(model);
        model.measure_scroll();
    });
    dom::listen(&window, "pagehide", false, move |_: Event| model.save());
    dom::listen(&window, "message", false, move |e: MessageEvent| {
        if model.source() == Source::Editor {
            // The extension sends the file again whenever it changes.
            if let Some(loaded) = host::read_message(&model.name(), &e.data()) {
                model.save();
                model.receive(loaded);
            }
        } else if e.data().as_string().as_deref() == Some(frame::RELOAD) {
            model.save();
            model.load();
        }
    });
}

#[component]
pub fn Viewer(file: File) -> impl IntoView {
    let model = Model::new(file);
    let search = NodeRef::<leptos::html::Input>::new();
    let window = rows::Window::new(model);
    listen(model, search);
    model.load();

    // Saved once per drawn frame while scrolling.
    let waiting = StoredValue::new(false);
    let scrolled = move || {
        model.measure_scroll();
        if !waiting.get_value() {
            waiting.set_value(true);
            dom::after_draw(move || {
                waiting.set_value(false);
                model.save();
            });
        }
    };
    let columns_open = move || model.popup.with_untracked(|p| matches!(p, popups::Popup::Columns { .. }));
    // The column list stays through scrolls: showing or hiding a column causes them.
    let rows_scrolled = move |_| {
        if !columns_open() {
            popups::close_menu(model);
        }
        scrolled();
    };
    let sideways = move |_| {
        if !columns_open() {
            popups::close(model);
        }
        scrolled();
    };
    let total = move || {
        let widths = model.widths.get();
        let columns: f64 = model.state.with(|s| s.shown()).iter().filter_map(|&c| widths.get(c)).sum();
        format!("{}px", columns + window.number_width.get())
    };

    view! {
        <toolbar::Toolbar model search/>
        <div id="frame">
            <div id="table" node_ref=model.table_box on:scroll=sideways>
                <div id="wide" style:width=total>
                    <header::Header model window/>
                    <div id="scroller" tabindex="0" node_ref=model.scroller on:scroll=rows_scrolled>
                        <rows::Rows model window/>
                    </div>
                </div>
            </div>
            <rows::Scrollbar model/>
        </div>
        <rows::CellBar model/>
        <toolbar::Sheets model/>
        <popups::Popups model/>
    }
}
