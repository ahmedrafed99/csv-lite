//! The outer page: the tab bar, and one frame per file that has been looked at.

use csv_lite_api::{frame, Event, Source, Tab};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{EventSource, HtmlIFrameElement, KeyboardEvent, MessageEvent, MouseEvent};

use crate::dom;

const ACTIVE: &str = "csv-lite:active";

#[derive(Clone, Copy)]
struct Tabs {
    files: RwSignal<Vec<Tab>>,
    active: RwSignal<String>,
    /// Frames that exist: (file id, stamp). Only ever appended to or removed, never
    /// reordered, since moving a frame reloads it.
    frames: RwSignal<Vec<(String, u64)>>,
}

fn frame_id(id: &str) -> String {
    format!("frame-{id}")
}

fn frame_of(id: &str) -> Option<HtmlIFrameElement> {
    dom::document().get_element_by_id(&frame_id(id))?.dyn_into().ok()
}

fn focus_frame(id: &str) {
    if let Some(frame) = frame_of(id) {
        let _ = frame.focus();
    }
}

fn reload(id: &str) {
    if let Some(window) = frame_of(id).and_then(|f| f.content_window()) {
        let _ = window.post_message(&JsValue::from_str(frame::RELOAD), &dom::origin());
    }
}

impl Tabs {
    fn show(self) {
        let files = self.files.get_untracked();
        let mut active = self.active.get_untracked();
        if !files.iter().any(|f| f.id == active) {
            active = files.last().map_or_else(String::new, |f| f.id.clone());
        }
        dom::store(ACTIVE, &active);
        self.frames.update(|frames| {
            frames.retain(|(id, stamp)| files.iter().any(|f| f.id == *id && f.stamp == *stamp));
            if let Some(file) = files.iter().find(|f| f.id == active) {
                if !frames.iter().any(|(id, _)| *id == active) {
                    frames.push((active.clone(), file.stamp));
                }
            }
        });
        let title = files.iter().find(|f| f.id == active).map_or("CSV Lite", |f| &f.name);
        dom::document().set_title(title);
        self.active.set(active.clone());
        dom::after_draw(move || focus_frame(&active));
    }

    fn select(self, id: String) {
        self.active.set(id);
        self.show();
    }

    fn close(self, id: &str) {
        dom::post(format!("close?id={id}"));
    }

    /// Ctrl + key, pressed here or in a file's frame. True when it was one of ours.
    fn shortcut(self, key: &str, shift: bool) -> bool {
        match key {
            "o" => dom::post("pick".into()),
            "w" => {
                let active = self.active.get_untracked();
                if !active.is_empty() {
                    self.close(&active);
                }
            }
            "tab" => {
                let files = self.files.get_untracked();
                let active = self.active.get_untracked();
                let Some(at) = files.iter().position(|f| f.id == active) else { return false };
                let step = if shift { files.len() - 1 } else { 1 };
                self.select(files[(at + step) % files.len()].id.clone());
            }
            _ => return false,
        }
        true
    }
}

#[component]
pub fn Shell(app: bool, source: Source) -> impl IntoView {
    // Which program serves this page.
    let host = if source == Source::Server { "CSV Lite" } else { "VS Code" };
    let tabs = Tabs {
        files: RwSignal::new(Vec::new()),
        active: RwSignal::new(dom::stored(ACTIVE).unwrap_or_default()),
        frames: RwSignal::new(Vec::new()),
    };
    let offline = RwSignal::new(false);
    let notice = RwSignal::new(None::<String>);

    if let Ok(events) = EventSource::new("events") {
        let lost = StoredValue::new(false);
        dom::listen(&events, "open", false, move |_: web_sys::Event| {
            offline.set(false);
            if lost.get_value() {
                // Files may have changed meanwhile.
                tabs.frames.get_untracked().iter().for_each(|(id, _)| reload(id));
            }
            lost.set_value(false);
        });
        dom::listen(&events, "error", false, move |_: web_sys::Event| {
            offline.set(true);
            lost.set_value(true);
        });
        dom::listen(&events, "message", false, move |e: MessageEvent| {
            let Some(event) = e.data().as_string().and_then(|t| serde_json::from_str(&t).ok()) else { return };
            match event {
                Event::Changed { id } => reload(&id),
                Event::Notice { text } => notice.set(Some(text)),
                Event::Files { files, focus } => {
                    tabs.files.set(files);
                    if let Some(id) = focus {
                        tabs.active.set(id);
                    }
                    tabs.show();
                }
            }
        });
    }

    if app {
        dom::listen(&dom::window(), "keydown", false, move |e: KeyboardEvent| {
            if e.ctrl_key() && tabs.shortcut(&e.key().to_lowercase(), e.shift_key()) {
                e.prevent_default();
            }
        });
        dom::listen(&dom::window(), "message", false, move |e: MessageEvent| {
            let Some(text) = e.data().as_string().filter(|_| e.origin() == dom::origin()) else { return };
            if let Some((key, shift)) = text.strip_prefix(frame::SHORTCUT).and_then(|s| s.rsplit_once(':')) {
                tabs.shortcut(key, shift == "1");
            }
        });
    }

    let empty = if app {
        "Open a file with + or Ctrl+O, or drop one here.".to_string()
    } else {
        format!("No files open. Click \"Open in browser\" on a file in {host}.")
    };
    view! {
        <div id="top">
            <div id="tabs">
                <For each=move || tabs.files.get() key=|f| f.id.clone() let:file>
                    {
                        let id = StoredValue::new(file.id.clone());
                        view! {
                            <div class="tab" class:on=move || tabs.active.get() == id.get_value() title=file.path.clone()
                                on:click=move |_| tabs.select(id.get_value())
                                // Middle click closes, as in browsers.
                                on:auxclick=move |e: MouseEvent| if e.button() == 1 { tabs.close(&id.get_value()) }>
                                {file.name.clone()}
                                <button title="Close tab (Ctrl+W)" on:click=move |e: MouseEvent| {
                                    e.stop_propagation();
                                    tabs.close(&id.get_value());
                                }>"×"</button>
                            </div>
                        }
                    }
                </For>
            </div>
            <button id="open" title="Open a file (Ctrl+O)" hidden=!app on:click=|_| dom::post("pick".into())>"+"</button>
        </div>
        <div id="offline" hidden=move || !offline.get()>
            {format!("Not connected to {host}. It reconnects by itself once it is open again.")}
        </div>
        <div id="notice" hidden=move || notice.with(Option::is_none)>
            <span>{move || notice.get()}</span>
            <button id="another" on:click=move |_| { dom::post("page".into()); notice.set(None); }>"Open another page"</button>
            <button id="dismiss" title="Close" on:click=move |_| notice.set(None)>"×"</button>
        </div>
        <div id="empty" hidden=move || tabs.files.with(|f| !f.is_empty())>{empty}</div>
        <div id="frames">
            <For each=move || tabs.frames.get() key=|f| f.clone() let:entry>
                {
                    let id = entry.0.clone();
                    let visible = {
                        let id = id.clone();
                        move || if tabs.active.get() == id { "visible" } else { "hidden" }
                    };
                    let loaded = {
                        let id = id.clone();
                        move |_| if tabs.active.get_untracked() == id { focus_frame(&id) }
                    };
                    view! {
                        // visibility, not display: a hidden frame keeps its size and scroll position.
                        <iframe id=frame_id(&id) src=format!("view?id={id}") allow="clipboard-write"
                            style:visibility=visible on:load=loaded></iframe>
                    }
                }
            </For>
        </div>
    }
}
