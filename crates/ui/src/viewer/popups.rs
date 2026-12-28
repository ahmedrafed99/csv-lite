//! Everything that floats: right-click menus, the column list, column name suggestions,
//! the values to tick and the filter help.

use std::cell::RefCell;
use std::collections::HashMap;

use csv_lite_engine::{fold, pick_list, ticked, toggle};
use gloo_timers::callback::Timeout;
use leptos::html::Input;
use leptos::prelude::*;
use web_sys::{Element, HtmlInputElement, KeyboardEvent, MouseEvent, ScrollIntoViewOptions, ScrollLogicalPosition};

use super::model::{count, Model, Outline};
use crate::dom;

#[derive(Clone)]
pub enum Action {
    Copy(String),
    Fit,
    Hide(Vec<usize>),
    Distinct(usize),
    ShowAll,
}

#[derive(Clone)]
pub struct Item {
    label: String,
    action: Action,
    /// What it will copy, outlined while the pointer is over it.
    outline: Outline,
}

#[derive(Clone)]
pub enum Popup {
    None,
    Menu { x: f64, y: f64, items: Vec<Item> },
    /// A checkbox per column. Stays open to change several.
    Columns { x: f64, y: f64 },
    /// Column names, while typing "@" in a filter.
    Suggest { column: usize, x: f64, y: f64, names: Vec<String>, active: usize },
    /// The values of a column with few of them.
    Pick { column: usize, x: f64, y: f64, width: f64, counts: HashMap<String, usize> },
}

const TIP_DELAY: u32 = 1000;
const TIP: &str = include_str!("tip.txt");

thread_local! {
    static TIP_TIMER: RefCell<Option<Timeout>> = const { RefCell::new(None) };
    static TIP_AT: RefCell<Option<RwSignal<Option<(f64, f64)>>>> = const { RefCell::new(None) };
}

pub fn close(model: Model) {
    model.outline.set(Outline::None);
    if !matches!(model.popup.get_untracked(), Popup::None) {
        model.popup.set(Popup::None);
    }
}

/// Close a right-click menu or the column list, not the lists under a filter.
pub fn close_menu(model: Model) {
    if model.popup.with_untracked(|p| matches!(p, Popup::Menu { .. } | Popup::Columns { .. })) {
        close(model);
    }
}

pub fn close_lists(model: Model) {
    if model.popup.with_untracked(|p| matches!(p, Popup::Suggest { .. } | Popup::Pick { .. })) {
        close(model);
    }
}

fn open_menu(model: Model, e: &MouseEvent, items: Vec<Item>) {
    e.prevent_default();
    if items.is_empty() {
        return;
    }
    model.popup.set(Popup::Menu { x: f64::from(e.client_x()), y: f64::from(e.client_y()), items });
    dom::keep_inside("menu");
}

fn item(label: impl Into<String>, action: Action) -> Item {
    Item { label: label.into(), action, outline: Outline::None }
}

pub fn open_row_menu(model: Model, e: &MouseEvent, r: usize, c: Option<usize>) {
    let copy = |label, text, outline| Item { label: String::from(label), action: Action::Copy(text), outline };
    let mut items = Vec::new();
    let selection = dom::text_selection();
    if !selection.is_empty() {
        items.push(copy("Copy selection", selection, Outline::None));
    }
    if let Some(c) = c {
        items.push(copy("Copy cell", model.value(r, c), Outline::Cell(r, c)));
    }
    items.push(copy("Copy row", model.row_text(r), Outline::Row(r)));
    open_menu(model, e, items);
}

pub fn open_column_menu(model: Model, e: &MouseEvent, c: usize) {
    let list: Vec<usize> = model.chosen.with_untracked(|s| {
        if s.contains(&c) { s.iter().copied().collect() } else { vec![c] }
    });
    let mut items = Vec::new();
    if model.can_hide(list.len()) {
        let label = if list.len() > 1 { format!("Hide {} columns", list.len()) } else { "Hide column".into() };
        items.push(item(label, Action::Hide(list.clone())));
    }
    if list.len() == 1 {
        items.push(item("Show distinct values", Action::Distinct(c)));
    }
    if model.state.with_untracked(|s| !s.hidden.is_empty()) {
        items.push(item("Show all columns", Action::ShowAll));
    }
    open_menu(model, e, items);
}

/// The top left corner holds the options for the whole table.
pub fn open_table_menu(model: Model, e: &MouseEvent) {
    let tick = if model.fit.get_untracked() { "✓ " } else { "" };
    open_menu(model, e, vec![item(format!("{tick}Don't clip cells"), Action::Fit)]);
}

pub fn open_columns(model: Model, under: &Element) {
    let rect = under.get_bounding_client_rect();
    model.popup.set(Popup::Columns { x: rect.left(), y: rect.bottom() + 2.0 });
    dom::keep_inside("menu");
}

fn act(model: Model, action: Action) {
    close(model);
    match action {
        Action::Copy(text) => model.copy(&text),
        Action::Fit => model.set_fit(!model.fit.get_untracked()),
        Action::Hide(list) => model.hide(list),
        Action::Distinct(c) => model.show_distinct(c),
        Action::ShowAll => model.set_hidden(Vec::new()),
    }
}

/// Where a list under a filter goes: left and bottom of the box, and its width.
fn under(input: &HtmlInputElement) -> (f64, f64, f64) {
    let rect = input.get_bounding_client_rect();
    (rect.left(), rect.bottom() + 2.0, rect.width())
}

/// True when the filter asks for a column name, whether or not one matches.
pub fn show_suggestions(model: Model, input: &HtmlInputElement, column: usize) -> bool {
    let value = input.value();
    let typed = value.strip_prefix('!').unwrap_or(&value);
    let typed = typed.strip_prefix('=').unwrap_or(typed).trim_start();
    let Some(part) = typed.strip_prefix('@') else { return false };
    let part = fold(part.trim());
    let order = model.state.with_untracked(|s| s.order.clone());
    let mut names: Vec<String> = order
        .into_iter()
        .filter(|&c| c != column)
        .map(|c| model.header(c).trim().to_string())
        .filter(|name| !name.is_empty() && fold(name).contains(&part))
        .collect();
    names.sort_by_key(|name| {
        let name = fold(name);
        if name == part { 0 } else if name.starts_with(&part) { 1 } else { 2 }
    });
    // Nothing left to suggest once the name is complete.
    if names.is_empty() || (names.len() == 1 && fold(&names[0]) == part) {
        close(model);
        return true;
    }
    hide_tip();
    let (x, y, _) = under(input);
    model.popup.set(Popup::Suggest { column, x, y, names, active: 0 });
    dom::keep_inside("suggest");
    true
}

pub fn show_picklist(
    model: Model,
    input: &HtmlInputElement,
    column: usize,
    text: &str,
    counts: impl FnOnce() -> HashMap<String, usize>,
) {
    let listed = model.choices.with_value(|all| {
        let choices = all.get(column)?.as_ref()?;
        pick_list(choices, &HashMap::new(), text).map(|_| ())
    });
    if listed.is_none() {
        return close(model);
    }
    hide_tip();
    // Counted once when the list opens.
    let counts = match model.popup.get_untracked() {
        Popup::Pick { column: open, counts, .. } if open == column => counts,
        _ => counts(),
    };
    let (x, y, width) = under(input);
    model.popup.set(Popup::Pick { column, x, y, width, counts });
    dom::keep_inside("picklist");
}

fn use_column(model: Model, column: usize, name: &str) {
    let not = model.state.with_untracked(|s| s.f.get(&column).is_some_and(|t| t.starts_with('!')));
    model.set_filter(column, format!("{}=@{name}", if not { "!" } else { "" }));
    close(model);
    model.apply();
}

fn tick_value(model: Model, column: usize, key: &str) {
    let text = model.state.with_untracked(|s| s.f.get(&column).cloned().unwrap_or_default());
    let text = model.choices.with_value(|all| all[column].as_ref().map_or_else(String::new, |c| toggle(c, &text, key)));
    model.set_filter(column, text);
    model.apply();
}

fn scroll_to_active() {
    dom::after_draw(|| {
        let Ok(Some(active)) = dom::document().query_selector("#suggest .active") else { return };
        let options = ScrollIntoViewOptions::new();
        options.set_block(ScrollLogicalPosition::Nearest);
        active.scroll_into_view_with_scroll_into_view_options(&options);
    });
}

/// Keys pressed in a filter while a list is open. True when the key was used.
pub fn list_key(model: Model, e: &KeyboardEvent) -> bool {
    let used = match model.popup.get_untracked() {
        Popup::Suggest { column, x, y, names, active } => {
            let n = names.len();
            let go = |active| {
                model.popup.set(Popup::Suggest { column, x, y, names: names.clone(), active });
                scroll_to_active();
            };
            match e.key().as_str() {
                "ArrowDown" => go((active + 1) % n),
                "ArrowUp" => go((active + n - 1) % n),
                "Enter" | "Tab" => use_column(model, column, &names[active]),
                "Escape" => close(model),
                _ => return false,
            }
            true
        }
        Popup::Pick { .. } if e.key() == "Escape" => {
            close(model);
            true
        }
        _ => false,
    };
    if used {
        e.prevent_default();
        e.stop_propagation();
    }
    used
}

pub fn hide_tip() {
    TIP_TIMER.with(|t| drop(t.borrow_mut().take()));
    TIP_AT.with(|at| {
        if let Some(at) = *at.borrow() {
            at.set(None);
        }
    });
}

/// The filter help, after the pointer rests on a filter. Our own tooltip,
/// because the delay of a "title" one cannot be set.
pub fn tip_soon(model: Model, input: NodeRef<Input>) {
    hide_tip();
    let timer = Timeout::new(TIP_DELAY, move || {
        // The column list is open in the same place.
        if model.popup.with_untracked(|p| matches!(p, Popup::Suggest { .. })) {
            return;
        }
        let Some(input) = input.get_untracked() else { return };
        let (x, y, _) = under(&input);
        TIP_AT.with(|at| {
            if let Some(at) = *at.borrow() {
                at.set(Some((x, y + 2.0)));
                dom::keep_inside("tip");
            }
        });
    });
    TIP_TIMER.with(|t| *t.borrow_mut() = Some(timer));
}

fn position(x: f64, y: f64) -> String {
    format!("left:{x}px;top:{y}px")
}

fn menu_view(model: Model, x: f64, y: f64, items: Vec<Item>) -> AnyView {
    let items = items.into_iter().map(|item| {
        let (action, outline) = (item.action, item.outline);
        view! {
            <div class="item" on:mouseenter=move |_| model.outline.set(outline)
                on:mouseleave=move |_| model.outline.set(Outline::None)
                on:click=move |_| act(model, action.clone())>{item.label}</div>
        }
    });
    view! { <div id="menu" style=position(x, y) on:contextmenu=|e: MouseEvent| e.prevent_default()>{items.collect_view()}</div> }.into_any()
}

fn columns_view(model: Model, x: f64, y: f64) -> AnyView {
    let order = model.state.with_untracked(|s| s.order.clone());
    let items = order.into_iter().map(|c| {
        let shown = move || model.state.with(|s| !s.hidden.contains(&c));
        let only_one = move || shown() && model.state.with(|s| s.shown().len() < 2);
        let name = model.header(c);
        view! {
            <label class="item">
                <input type="checkbox" prop:checked=shown disabled=only_one on:change=move |_| {
                    if shown() {
                        model.hide(vec![c]);
                    } else {
                        let mut hidden = model.state.with_untracked(|s| s.hidden.clone());
                        hidden.retain(|&x| x != c);
                        model.set_hidden(hidden);
                    }
                }/>
                {if name.is_empty() { format!("column {}", c + 1) } else { name }}
            </label>
        }
    });
    view! {
        <div id="menu" class="columns" style=position(x, y)>
            <div class="item" on:click=move |_| model.set_hidden(Vec::new())>"Show all columns"</div>
            {items.collect_view()}
        </div>
    }
    .into_any()
}

fn suggest_view(model: Model, column: usize, x: f64, y: f64, names: Vec<String>, active: usize) -> AnyView {
    let items = names.into_iter().enumerate().map(|(i, name)| {
        let chosen = name.clone();
        view! {
            // mousedown, not click: the input must keep its focus.
            <div class="item" class:active=i == active on:mousedown=move |e: MouseEvent| {
                e.prevent_default();
                if e.button() == 0 {
                    use_column(model, column, &chosen);
                }
            }>{name}</div>
        }
    });
    view! { <div id="suggest" style=position(x, y) on:mousedown=|e: MouseEvent| e.prevent_default()>{items.collect_view()}</div> }.into_any()
}

fn pick_view(model: Model, column: usize, x: f64, y: f64, width: f64, counts: HashMap<String, usize>) -> AnyView {
    // Follows the typed text, and the ticks made here.
    let items = move || {
        let text = model.state.with(|s| s.f.get(&column).cloned().unwrap_or_default());
        let on = ticked(&text);
        let list = model.choices.with_value(|all| {
            all.get(column).and_then(Option::as_ref).and_then(|c| pick_list(c, &counts, &text)).unwrap_or_default()
        });
        list.into_iter()
            .map(|(choice, n)| {
                let key = choice.key.clone();
                let checked = on.contains(&choice.key);
                let label = if choice.label.is_empty() { "(empty)".into() } else { choice.label };
                view! {
                    <div class="item" class:none=n == 0 on:mousedown=move |e: MouseEvent| {
                        e.prevent_default();
                        if e.button() == 0 {
                            tick_value(model, column, &key);
                        }
                    }>
                        <input type="checkbox" prop:checked=checked/>
                        <span class="name">{label}</span>
                        <span class="n">{count(n)}</span>
                    </div>
                }
            })
            .collect_view()
    };
    let style = format!("{};min-width:{width}px", position(x, y));
    view! { <div id="picklist" style=style on:mousedown=|e: MouseEvent| e.prevent_default()>{items}</div> }.into_any()
}

#[component]
pub fn Popups(model: Model) -> impl IntoView {
    let tip = RwSignal::new(None::<(f64, f64)>);
    TIP_AT.with(|at| *at.borrow_mut() = Some(tip));
    let popup = move || match model.popup.get() {
        Popup::None => ().into_any(),
        Popup::Menu { x, y, items } => menu_view(model, x, y, items),
        Popup::Columns { x, y } => columns_view(model, x, y),
        Popup::Suggest { column, x, y, names, active } => suggest_view(model, column, x, y, names, active),
        Popup::Pick { column, x, y, width, counts } => pick_view(model, column, x, y, width, counts),
    };
    view! {
        {popup}
        <div id="tip" hidden=move || tip.with(Option::is_none)
            style=move || tip.get().map(|(x, y)| position(x, y))>{TIP}</div>
    }
}
