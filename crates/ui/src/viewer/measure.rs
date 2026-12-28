//! Column widths. Columns are sized from a sample of rows and longer text is clipped;
//! with "Don't clip cells" they fit the text on screen instead.

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

use super::model::Model;
use crate::dom;

const MIN_COLUMN: f64 = 60.0;
const MAX_CLIPPED: f64 = 360.0;
pub const MAX_COLUMN: f64 = 1200.0;
const SAMPLE: usize = 200;

thread_local! {
    static CONTEXT: Option<CanvasRenderingContext2d> = dom::document()
        .create_element("canvas")
        .ok()
        .and_then(|c| c.dyn_into::<HtmlCanvasElement>().ok())
        .and_then(|c| c.get_context("2d").ok().flatten())
        .and_then(|c| c.dyn_into().ok());
}

fn text_width(text: &str) -> f64 {
    let font = dom::document()
        .body()
        .and_then(|body| dom::window().get_computed_style(&body).ok().flatten())
        .and_then(|style| style.get_property_value("font").ok())
        .unwrap_or_default();
    CONTEXT.with(|context| {
        context.as_ref().map_or(0.0, |context| {
            context.set_font(&font);
            context.measure_text(text).map_or(0.0, |m| m.width())
        })
    })
}

/// The width that shows the header and these cells.
pub fn fit(header: &str, mut cells: Vec<String>, max: f64) -> f64 {
    let mut px = text_width(&format!("{header} ▼")) + 24.0; // header + sort arrow + resize handle
    // Character count is a cheap proxy for pixel width: only measure the longest few.
    cells.sort_by_key(|v| std::cmp::Reverse(v.chars().count()));
    for v in cells.iter().take(3) {
        px = px.max(text_width(v) + 17.0); // padding + border
    }
    px.ceil().clamp(MIN_COLUMN, max)
}

pub fn sample(model: Model, c: usize) -> f64 {
    let cells = model.table.with_value(|t| (0..t.rows.len().min(SAMPLE)).map(|r| t.cell(r, c).to_string()).collect());
    fit(&model.header(c), cells, MAX_CLIPPED)
}

/// The # column fits this row number (digits plus room for the copy button).
pub fn number_column(n: usize) -> f64 {
    (n.to_string().len() as f64 * 8.0 + 36.0).max(48.0)
}
