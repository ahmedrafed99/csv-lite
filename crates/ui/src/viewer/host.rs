//! Where the table runs decides how it gets its file and keeps its state:
//! the desktop app's pages, the extension's browser page, or a VS Code editor tab.

use csv_lite_api::{Layout, Loaded, SavedLayout, Source, ViewState};
use gloo_net::http::{Request, Response};
use serde::{Deserialize, Serialize};
use wasm_bindgen::{JsCast, JsValue};

use crate::dom;

/// The state a viewer keeps, and which opening of the file it belongs to.
#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub stamp: u64,
    pub state: ViewState,
}

thread_local! {
    /// The object VS Code gives a webview. It may be asked for only once.
    static VSCODE: JsValue = acquire();
}

fn acquire() -> JsValue {
    let get = || {
        let function = js_sys::Reflect::get(&dom::window(), &"acquireVsCodeApi".into()).ok()?;
        function.dyn_into::<js_sys::Function>().ok()?.call0(&JsValue::UNDEFINED).ok()
    };
    get().unwrap_or(JsValue::UNDEFINED)
}

fn call(method: &str, argument: Option<&JsValue>) -> JsValue {
    VSCODE.with(|api| {
        let Some(function) = js_sys::Reflect::get(api, &method.into()).ok().and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        else {
            return JsValue::UNDEFINED;
        };
        let result = match argument {
            Some(argument) => function.call1(api, argument),
            None => function.call0(api),
        };
        result.unwrap_or(JsValue::UNDEFINED)
    })
}

/// None for a value JSON has no text for, such as `undefined`.
fn as_json(value: &JsValue) -> Option<String> {
    JsValue::from(js_sys::JSON::stringify(value).ok()?).as_string()
}

/// A message to the extension.
pub fn tell<T: Serialize>(message: &T) {
    if let Some(value) = serde_json::to_string(message).ok().and_then(|t| js_sys::JSON::parse(&t).ok()) {
        call("postMessage", Some(&value));
    }
}

pub fn read_state(source: Source, key: &str) -> Option<Saved> {
    if source != Source::Editor {
        return dom::stored(key);
    }
    serde_json::from_str(&as_json(&call("getState", None))?).ok()
}

pub fn write_state(source: Source, key: &str, saved: &Saved) {
    if source != Source::Editor {
        return dom::store(key, saved);
    }
    if let Some(value) = serde_json::to_string(saved).ok().and_then(|t| js_sys::JSON::parse(&t).ok()) {
        call("setState", Some(&value));
    }
}

pub fn save_layout(source: Source, change: &Layout) {
    match source {
        Source::Editor => tell(change),
        _ => dom::post_json("layout".into(), change),
    }
}

pub fn copy(source: Source, text: &str) {
    match source {
        Source::Editor => tell(&serde_json::json!({ "type": "copy", "text": text })),
        _ => {
            let _ = dom::window().navigator().clipboard().write_text(text).unchecked_into::<js_sys::Promise>();
        }
    }
}

/// The extension's browser page takes the editor's colours with it.
fn theme() -> serde_json::Value {
    let document = dom::document();
    let css = document.document_element().and_then(|e| e.get_attribute("style")).unwrap_or_default();
    let kind = document.body().map(|b| b.class_name()).unwrap_or_default();
    serde_json::json!({ "css": css, "kind": kind })
}

pub fn open_in_browser(source: Source, url: String, state: &ViewState) {
    match source {
        Source::Editor => tell(&serde_json::json!({ "type": "openInBrowser", "state": state, "theme": theme() })),
        _ => dom::post_json(url, state),
    }
}

pub fn open_as_text(source: Source, url: String) {
    match source {
        Source::Editor => tell(&serde_json::json!({ "type": "openAsText" })),
        _ => dom::post(url),
    }
}

/// The rows of a file the extension sent as bytes.
pub fn parse(name: &str, bytes: &[u8], layout: SavedLayout) -> Result<Loaded, String> {
    let table = csv_lite_table::read(name, bytes, 0)?;
    Ok(Loaded { sheets: table.sheets, sheet: table.sheet, rows: table.rows, layout })
}

async fn get(url: &str) -> Result<Response, String> {
    let response = Request::get(url).send().await.map_err(|e| e.to_string())?;
    if !response.ok() {
        return Err(response.text().await.unwrap_or_default());
    }
    Ok(response)
}

/// The desktop app's server sends rows.
pub async fn fetch_rows(url: &str) -> Result<Loaded, String> {
    let text = get(url).await?.text().await.map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// The extension's server sends the file itself, and the layout apart.
pub async fn fetch_file(name: &str, url: &str) -> Result<Loaded, String> {
    let bytes = get(url).await?.binary().await.map_err(|e| e.to_string())?;
    let layout = get("layout").await?.text().await.map_err(|e| e.to_string())?;
    let layout = serde_json::from_str(&layout).map_err(|e| e.to_string())?;
    parse(name, &bytes, layout)
}

/// A "data" message from the extension: the file's bytes and the layout.
pub fn read_message(name: &str, data: &JsValue) -> Option<Result<Loaded, String>> {
    let field = |key: &str| js_sys::Reflect::get(data, &key.into()).unwrap_or(JsValue::UNDEFINED);
    match field("type").as_string()?.as_str() {
        "error" => Some(Err(field("message").as_string().unwrap_or_default())),
        "data" => {
            let bytes = js_sys::Uint8Array::new(&field("bytes")).to_vec();
            let part = |key: &str| as_json(&field(key));
            let layout = SavedLayout {
                orders: part("orders").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
                hidden: part("hidden").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default(),
                fit: field("fit").as_bool().unwrap_or(false),
            };
            Some(parse(name, &bytes, layout))
        }
        _ => None,
    }
}
