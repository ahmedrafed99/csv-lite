//! Small helpers around the browser.

use csv_lite_api::{Page, PAGE_ELEMENT};
use gloo_events::{EventListener, EventListenerOptions};
use gloo_net::http::Request;
use serde::de::DeserializeOwned;
use serde::Serialize;
use wasm_bindgen::JsCast;
use web_sys::{Element, Event, EventTarget, HtmlElement};

pub fn window() -> web_sys::Window {
    web_sys::window().expect("a window")
}

pub fn document() -> web_sys::Document {
    window().document().expect("a document")
}

pub fn page() -> Page {
    let text = document().get_element_by_id(PAGE_ELEMENT).and_then(|e| e.text_content()).unwrap_or_default();
    serde_json::from_str(&text).expect("the page describes itself")
}

pub fn origin() -> String {
    window().location().origin().unwrap_or_default()
}

pub fn inner_size() -> (f64, f64) {
    let w = window();
    let get = |v: Result<wasm_bindgen::JsValue, _>| v.ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
    (get(w.inner_width()), get(w.inner_height()))
}

/// sessionStorage, which keeps the page as it was across a refresh.
pub fn stored<T: DeserializeOwned>(key: &str) -> Option<T> {
    let text = window().session_storage().ok()??.get_item(key).ok()??;
    serde_json::from_str(&text).ok()
}

pub fn store<T: Serialize>(key: &str, value: &T) {
    if let (Ok(Some(storage)), Ok(text)) = (window().session_storage(), serde_json::to_string(value)) {
        let _ = storage.set_item(key, &text);
    }
}

/// A request that nothing waits for.
pub fn post(url: String) {
    wasm_bindgen_futures::spawn_local(async move {
        let _ = Request::post(&url).send().await;
    });
}

pub fn post_json<T: Serialize>(url: String, body: &T) {
    let Ok(request) = Request::post(&url).json(body) else { return };
    wasm_bindgen_futures::spawn_local(async move {
        let _ = request.send().await;
    });
}

/// Listens for as long as the page lives. `preventDefault` works in the handler.
pub fn listen<E: JsCast + 'static>(target: &EventTarget, kind: &'static str, capture: bool, handler: impl Fn(E) + 'static) {
    let mut options = EventListenerOptions::enable_prevent_default();
    if capture {
        options.phase = gloo_events::EventListenerPhase::Capture;
    }
    EventListener::new_with_options(target, kind, options, move |event: &Event| {
        handler(event.clone().unchecked_into());
    })
    .forget();
}

/// Run after the page has been drawn with the latest changes.
pub fn after_draw(run: impl FnOnce() + 'static) {
    leptos::prelude::request_animation_frame(run);
}

pub fn element(id: &str) -> Option<HtmlElement> {
    document().get_element_by_id(id)?.dyn_into().ok()
}

/// Keep a popup inside the window: move it left or up when it would stick out.
pub fn keep_inside(id: &'static str) {
    after_draw(move || {
        let Some(popup) = element(id) else { return };
        let (width, height) = inner_size();
        let rect = popup.get_bounding_client_rect();
        let style = popup.style();
        let left = rect.left().min(width - rect.width() - 8.0).max(0.0);
        let _ = style.set_property("left", &format!("{left}px"));
        if id == "menu" {
            let top = rect.top().min(height - rect.height() - 4.0).max(0.0);
            let _ = style.set_property("top", &format!("{top}px"));
        }
    });
}

pub fn text_selection() -> String {
    window().get_selection().ok().flatten().map(|s| String::from(s.to_string())).unwrap_or_default()
}

pub fn select_contents(element: &Element) {
    if let Ok(Some(selection)) = window().get_selection() {
        let _ = selection.select_all_children(element);
    }
}

/// True when typing goes to an input box.
pub fn typing() -> bool {
    document().active_element().is_some_and(|e| e.tag_name() == "INPUT")
}
