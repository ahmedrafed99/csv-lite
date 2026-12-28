//! The bar above the table, the bar shown while columns are ticked, the sheet tabs and help.

use std::collections::BTreeSet;

use csv_lite_api::Source;
use leptos::prelude::*;
use web_sys::{MouseEvent, PointerEvent};

use super::host;
use super::model::{count, Model};
use super::popups;
use crate::dom;

const HELP: &str = include_str!("help.html");
/// About the desktop app's own window and files.
const HELP_APP: &str = include_str!("help-app.html");

fn summary(model: Model) -> String {
    if let Some(status) = model.status.get() {
        return status;
    }
    let (rows, columns) = model.table.with_value(|t| (t.rows.len(), t.header.len()));
    model.out.with(|out| {
        let mut text = String::new();
        if out.filtered {
            text = format!("{} of ", count(out.view.len()));
        }
        text += &format!("{} rows · {columns} columns", count(rows));
        if let Some((c, _)) = out.distinct {
            text += &format!(" · distinct {}", model.header(c).trim());
        }
        if out.ranked {
            text += " · best matches first";
        }
        text
    })
}

#[component]
pub fn Toolbar(model: Model, search: NodeRef<leptos::html::Input>) -> impl IntoView {
    let menu = RwSignal::new(false);
    let app_help = if model.source() == Source::Server { HELP_APP } else { "" };
    let help = HELP.replacen("</h2>", &format!("</h2>{app_help}"), 1);
    let (app, excel) = model.file.with_value(|f| (f.app, f.excel));
    dom::listen(&dom::document(), "click", false, move |_: MouseEvent| {
        if menu.get_untracked() {
            menu.set(false);
        }
    });
    let hidden = move || model.state.with(|s| s.hidden.len());
    let reordered = move || model.state.with(|s| s.order.iter().enumerate().any(|(i, &c)| i != c));
    let option = move |get: fn(&csv_lite_api::ViewState) -> bool| move || model.state.with(get);
    view! {
        <div id="bar">
            <input id="search" type="search" placeholder="Search all columns" node_ref=search
                prop:value=move || model.state.with(|s| s.q.clone())
                class:expr=move || model.out.with(|o| o.expr) class:bad=move || model.out.with(|o| o.bad)
                on:input=move |e| {
                    model.state.update(|s| s.q = event_target_value(&e));
                    model.apply_soon();
                }/>
            <label class="option" title="Ticked: only rows containing every word. Unticked: rows with any of the words, best matches first.">
                <input type="checkbox" prop:checked=option(|s| s.all) on:change=move |e| {
                    model.state.update(|s| s.all = event_target_checked(&e));
                    model.apply();
                }/>
                " Match all words"
            </label>
            <label class="option" title="Ticked: a space before what you type means a word starts there, a space after means it ends there.">
                <input type="checkbox" prop:checked=option(|s| s.spaces) on:change=move |e| {
                    model.state.update(|s| s.spaces = event_target_checked(&e));
                    model.apply();
                }/>
                " Spaces count"
            </label>
            <span id="info">{move || summary(model)}</span>
            <button id="clear" hidden=move || !model.out.with(|o| o.filtered) on:click=move |_| model.clear_filters()>
                "Clear filters"
            </button>
            <button id="show-hidden" hidden=move || hidden() == 0 on:click=move |e: MouseEvent| {
                popups::open_columns(model, &event_target::<web_sys::Element>(&e));
            }>{move || format!("{} hidden ▾", hidden())}</button>
            <button id="reset" hidden=move || !reordered() on:click=move |_| model.reset_order()>"Reset columns"</button>
            <button id="browser" hidden=!app on:click=move |_| {
                model.save();
                let mut state = model.state.get_untracked();
                (state.top, state.left) = (0.0, 0.0);
                host::open_in_browser(model.source(), model.url("browser"), &state);
            }>"Open in browser"</button>
            <button id="astext" hidden=!app || excel on:click=move |_| host::open_as_text(model.source(), model.url("astext"))>"Open as text"</button>
            <button id="more" class="plain" title="More" on:click=move |e: MouseEvent| {
                e.stop_propagation();
                menu.update(|open| *open = !*open);
            }>"⋮"</button>
            <div id="moremenu" hidden=move || !menu.get() on:click=|e: MouseEvent| e.stop_propagation()>
                <button id="helpitem" class="plain" on:click=move |_| {
                    menu.set(false);
                    model.help.set(true);
                }>"Help & documentation"</button>
            </div>
        </div>
        <ColumnBar model/>
        <div id="help" hidden=move || !model.help.get() on:click=move |e: MouseEvent| {
            if event_target::<web_sys::Element>(&e).id() == "help" {
                model.help.set(false);
            }
        }>
            <div id="helpbox">
                <button id="helpclose" class="plain" title="Close" on:click=move |_| model.help.set(false)>"×"</button>
                <div id="helptext" inner_html=help></div>
            </div>
        </div>
    }
}

/// Covers the toolbar while columns are ticked, so the table does not move under the pointer.
#[component]
fn ColumnBar(model: Model) -> impl IntoView {
    let chosen = move || model.chosen.with(BTreeSet::len);
    // The unticked columns beyond the leftmost or rightmost ticked one.
    let beyond = move |left: bool| {
        let shown = model.state.with(|s| s.shown());
        model.chosen.with(|ticked| {
            let mut at = shown.iter().enumerate().filter(|(_, c)| ticked.contains(c)).map(|(i, _)| i);
            let Some(first) = at.next() else { return Vec::new() };
            let last = at.next_back().unwrap_or(first);
            if left { shown[..first].to_vec() } else { shown[last + 1..].to_vec() }
        })
    };
    let tick = move |left: bool| {
        let list = beyond(left);
        model.chosen.update(|s| s.extend(list));
    };
    let too_many = move || !model.can_hide(chosen());
    let height = move || {
        chosen();
        format!("{}px", dom::element("bar").map_or(0, |b| b.offset_height()))
    };
    view! {
        <div id="column-bar" hidden=move || chosen() == 0 style:min-height=height
            on:pointerdown=|e: PointerEvent| e.stop_propagation()>
            <span>{move || format!("{} column{} selected", chosen(), if chosen() > 1 { "s" } else { "" })}</span>
            <button disabled=move || beyond(true).is_empty() on:click=move |_| tick(true)>"← Select all left"</button>
            <button disabled=move || beyond(false).is_empty() on:click=move |_| tick(false)>"Select all right →"</button>
            <button disabled=too_many title=move || if too_many() { "At least one column must stay" } else { "" }
                on:click=move |_| model.hide(model.chosen.get_untracked().into_iter().collect())>"Hide"</button>
            <button on:click=move |_| model.chosen.update(BTreeSet::clear)>"Cancel"</button>
        </div>
    }
}

/// The sheets of a workbook.
#[component]
pub fn Sheets(model: Model) -> impl IntoView {
    view! {
        <div id="sheets" hidden=move || model.sheets.with(Vec::is_empty)>
            {move || model.sheets.get().into_iter().enumerate().map(|(i, name)| view! {
                <button class="plain" class:on=i == model.sheet on:click=move |_| model.open_sheet(i)>{name}</button>
            }).collect_view()}
        </div>
    }
}
