//! The rows on screen (only those are drawn), the value bar below and the scrollbar.

use csv_lite_engine::segments;
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use web_sys::{MouseEvent, PointerEvent};

use super::measure;
use super::model::{count, Model, Outline};
use super::popups;
use crate::dom;

const ROW: f64 = 24.0; // row height in px, must match viewer.css
const MAX_HEIGHT: f64 = 15e6; // browsers cap element height; scale scrolling past this

/// The rows to draw, and where the first one goes.
#[derive(Clone, Copy, PartialEq)]
struct Range {
    first: usize,
    last: usize,
    offset: f64,
}

fn range(total: usize, top: f64, visible: f64) -> Range {
    let height = (total as f64 * ROW).min(MAX_HEIGHT);
    let fits = (visible / ROW).ceil() + 10.0;
    let (first, offset) = if total as f64 * ROW <= MAX_HEIGHT {
        let first = (top / ROW - 5.0).floor().max(0.0);
        (first, first * ROW)
    } else {
        let ratio = top / (height + ROW - visible).max(1.0);
        let first = (ratio * (total as f64 - fits + 10.0)).floor().max(0.0);
        (first, top.min(height - fits * ROW))
    };
    Range { first: first as usize, last: total.min((first + fits) as usize), offset }
}

/// The highlighted text of a value.
fn painted(model: Model, value: &str, column: usize, fit: Option<usize>) -> Vec<AnyView> {
    model.out.with_untracked(|out| {
        segments(value, column, &out.marks, fit)
            .into_iter()
            .map(|s| if s.marked { view! { <mark>{s.text}</mark> }.into_any() } else { s.text.into_any() })
            .collect()
    })
}

fn cell(model: Model, r: usize, c: usize) -> impl IntoView {
    let text = NodeRef::<leptos::html::Span>::new();
    let width = move || model.widths.with(|w| w.get(c).copied().unwrap_or(0.0));
    let content = move || {
        // 9px: capitals are wide.
        let fit = (model.unclipped.get() != Some((r, c))).then(|| ((width() - 16.0) / 9.0).max(0.0) as usize);
        painted(model, &model.value(r, c), c, fit)
    };
    let stands_for = model.out.with_untracked(|out| {
        out.distinct.as_ref().filter(|(column, _)| *column == c).and_then(|(_, counts)| counts.get(&r).copied())
    });
    let ticked = move || model.copied.get() == Some((r, Some(c)));
    view! {
        <span class="td"
            class:sel=move || model.selected.get() == Some((r, c))
            class:pick=move || model.outline.get() == Outline::Cell(r, c)
            class:counted=stands_for.is_some()
            style:width=move || format!("{}px", width())
            on:click=move |_| {
                model.selected.set(Some((r, c)));
                if dom::text_selection().is_empty() {
                    if let Some(scroller) = model.scroller.get_untracked() {
                        let _ = scroller.focus();
                    }
                }
            }
            on:dblclick=move |_| {
                model.unclipped.set(Some((r, c)));
                // Once the unshortened text is in place. Not tied to a screen frame:
                // those are delayed while the window is in the background.
                Timeout::new(0, move || {
                    if let Some(text) = text.get_untracked() {
                        dom::select_contents(&text);
                    }
                })
                .forget();
            }
            on:contextmenu=move |e: MouseEvent| popups::open_row_menu(model, &e, r, Some(c))>
            <span node_ref=text>{content}</span>
            {stands_for.map(|n| view! { <span class="cnt">{count(n)}</span> })}
            <button class="copy copy-cell" class:done=ticked title="Copy cell"
                on:mousedown=|e: MouseEvent| e.prevent_default()
                on:dblclick=|e: MouseEvent| e.stop_propagation()
                on:click=move |e: MouseEvent| {
                    e.stop_propagation();
                    model.copy_with_tick(&model.value(r, c), Some((r, Some(c))));
                }></button>
        </span>
    }
}

fn row(model: Model, r: usize, k: usize, number_width: Memo<f64>, place: Memo<Range>) -> impl IntoView {
    let cells: Vec<_> = model.state.with_untracked(|s| s.shown()).into_iter().map(|c| cell(model, r, c)).collect();
    let top = move || {
        let at = place.get();
        format!("{}px", at.offset + (k as f64 - at.first as f64) * ROW)
    };
    view! {
        <div class="row" class:odd=k % 2 == 1 class:pick=move || model.outline.get() == Outline::Row(r) style:top=top>
            <span class="num" style:width=move || format!("{}px", number_width.get())
                on:contextmenu=move |e: MouseEvent| popups::open_row_menu(model, &e, r, None)>
                {r + 1}
                <button class="copy copy-row" class:done=move || model.copied.get() == Some((r, None)) title="Copy row"
                    on:mousedown=|e: MouseEvent| e.prevent_default()
                    on:click=move |_| model.copy_with_tick(&model.row_text(r), Some((r, None)))></button>
            </span>
            {cells}
        </div>
    }
}

/// The rows to draw now, and the width of the # column: shared with the header.
#[derive(Clone, Copy)]
pub struct Window {
    place: Memo<Range>,
    pub number_width: Memo<f64>,
}

impl Window {
    pub fn new(model: Model) -> Self {
        let place = Memo::new(move |_| {
            let (top, visible, _) = model.scroll.get();
            model.out.with(|out| range(out.view.len(), top, visible))
        });
        let number_width = Memo::new(move |_| {
            let at = place.get();
            let biggest = model.out.with(|out| {
                out.view.get(at.first..at.last.min(out.view.len())).and_then(|v| v.iter().max().copied())
            });
            match biggest {
                Some(r) => measure::number_column(r + 1),
                None => measure::number_column(model.table.with_value(|t| t.rows.len())),
            }
        });
        // "Don't clip cells": widen the columns to the text on screen.
        Effect::new(move |_| {
            let at = place.get();
            model.version.track();
            if !model.fit.get() {
                return;
            }
            let shown = model.state.with_untracked(|s| s.shown());
            let mut widths = model.widths.get_untracked();
            let before = widths.clone();
            model.out.with_untracked(|out| {
                let visible = out.view.get(at.first..at.last.min(out.view.len())).unwrap_or(&[]);
                for c in shown {
                    if c < widths.len() && !model.manual.with_value(|m| m.contains(&c)) {
                        let cells = visible.iter().map(|&r| model.value(r, c)).collect();
                        widths[c] = measure::fit(&model.header(c), cells, measure::MAX_COLUMN);
                    }
                }
            });
            if widths != before {
                model.widths.set(widths);
            }
        });
        Self { place, number_width }
    }
}

#[component]
pub fn Rows(model: Model, window: Window) -> impl IntoView {
    let Window { place, number_width } = window;
    let visible = move || {
        let version = model.version.get();
        let at = place.get();
        model.out.with_untracked(|out| {
            (at.first..at.last.min(out.view.len())).map(|k| (version, k, out.view[k])).collect::<Vec<_>>()
        })
    };
    let height = move || format!("{}px", model.out.with(|o| (o.view.len() as f64 * ROW).min(MAX_HEIGHT)));
    view! {
        <div id="body" style:height=height>
            <For each=visible key=|row| *row
                children=move |(_, k, r)| row(model, r, k, number_width, place)/>
        </div>
    }
}

/// The full value of the selected cell.
#[component]
pub fn CellBar(model: Model) -> impl IntoView {
    view! {
        <div id="cell">{move || {
            model.version.track();
            model.selected.get().map(|(r, c)| {
                view! { {model.header(c)} ": " <span>{painted(model, &model.value(r, c), c, None)}</span> }
            })
        }}</div>
    }
}

/// The native scrollbar would sit at the far right of the wide table, so the rows'
/// own scrollbar is hidden and this one stays at the window's edge.
#[component]
pub fn Scrollbar(model: Model) -> impl IntoView {
    let bar = NodeRef::<leptos::html::Div>::new();
    let thumb = NodeRef::<leptos::html::Div>::new();
    let drag = StoredValue::new(None::<(f64, f64)>); // pointer y and scroll top at the start
    let active = RwSignal::new(false);
    let size = move || {
        let (_, visible, total) = model.scroll.get();
        (visible * visible / total.max(1.0)).max(28.0)
    };
    let hidden = move || {
        let (_, visible, total) = model.scroll.get();
        total <= visible
    };
    let bar_top = move || {
        model.scroll.track();
        format!("{}px", model.scroller.get().map_or(0, |s| s.offset_top()))
    };
    let thumb_top = move || {
        let (top, visible, total) = model.scroll.get();
        format!("{}px", top / (total - visible).max(1.0) * (visible - size()))
    };
    let scroll_to = move |to: f64| {
        if let Some(scroller) = model.scroller.get_untracked() {
            scroller.set_scroll_top(to as i32);
        }
    };
    let release = move |_: PointerEvent| {
        drag.set_value(None);
        active.set(false);
    };
    view! {
        <div id="vbar" node_ref=bar hidden=hidden style:top=bar_top style:height=move || format!("{}px", model.scroll.get().1)
            on:pointerdown=move |e: PointerEvent| {
                let Some(thumb) = thumb.get_untracked() else { return };
                let above = f64::from(e.client_y()) < thumb.get_bounding_client_rect().top();
                let (top, visible, _) = model.scroll.get_untracked();
                scroll_to(top + if above { -0.9 } else { 0.9 } * visible);
            }>
            <div id="thumb" node_ref=thumb class:active=move || active.get() style:height=move || format!("{}px", size())
                style:top=thumb_top
                on:pointerdown=move |e: PointerEvent| {
                    e.stop_propagation();
                    e.prevent_default();
                    if let Some(thumb) = thumb.get_untracked() {
                        let _ = thumb.set_pointer_capture(e.pointer_id());
                    }
                    active.set(true);
                    drag.set_value(Some((f64::from(e.client_y()), model.scroll.get_untracked().0)));
                }
                on:pointermove=move |e: PointerEvent| {
                    let (Some((y, top)), Some(bar), Some(thumb)) = (drag.get_value(), bar.get_untracked(), thumb.get_untracked())
                    else { return };
                    let free = f64::from(bar.client_height() - thumb.offset_height()).max(1.0);
                    let (_, visible, total) = model.scroll.get_untracked();
                    scroll_to(top + (f64::from(e.client_y()) - y) * (total - visible) / free);
                }
                on:pointerup=release></div>
        </div>
    }
}
