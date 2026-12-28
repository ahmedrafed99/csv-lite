//! Column headers (sort, resize, move, tick) and the filter row under them.

use csv_lite_engine::{count_choices, Filter};
use gloo_timers::callback::{Interval, Timeout};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{DomRect, Element, KeyboardEvent, MouseEvent, PointerEvent};

use super::model::Model;
use super::popups;
use super::rows::Window;
use crate::dom;

#[derive(Clone, Copy)]
struct Resize {
    column: usize,
    x: f64,
    width: f64,
}

#[derive(Clone, Copy)]
struct Move {
    column: usize,
    start: f64,
    x: f64,
    pointer: i32,
    active: bool,
    /// Where it would land, among the shown columns.
    to: usize,
}

/// left, top, width, height
type Area = (f64, f64, f64, f64);

/// Dragging a header's edge (width) or the header itself (order).
#[derive(Clone, Copy)]
struct Drag {
    model: Model,
    head: NodeRef<leptos::html::Div>,
    filters: NodeRef<leptos::html::Div>,
    resize: StoredValue<Option<Resize>>,
    moving: StoredValue<Option<Move>>,
    /// Set by a move until the click that follows it, which must not sort.
    moved: StoredValue<bool>,
    /// The dragged column, and the line where it would land.
    shade: RwSignal<Option<(Area, Area)>>,
    edge: StoredValue<Option<Interval>, LocalStorage>,
}

impl Drag {
    fn headers(self) -> Vec<(usize, DomRect)> {
        let Some(head) = self.head.get_untracked() else { return Vec::new() };
        let Ok(list) = head.query_selector_all(".th") else { return Vec::new() };
        (0..list.length())
            .filter_map(|i| list.item(i)?.dyn_into::<Element>().ok())
            .filter_map(|th| Some((th.get_attribute("data-c")?.parse().ok()?, th.get_bounding_client_rect())))
            .collect()
    }

    /// The part of a column on screen, from the header to the last row.
    fn area(self, left: f64, width: f64) -> Area {
        let (Some(head), Some(filters), Some(scroller)) =
            (self.head.get_untracked(), self.filters.get_untracked(), self.model.scroller.get_untracked())
        else {
            return (left, 0.0, width, 0.0);
        };
        let body = scroller.first_element_child().map_or(0.0, |b| b.get_bounding_client_rect().bottom());
        let top = head.get_bounding_client_rect().top();
        let visible = scroller.get_bounding_client_rect().top() + f64::from(scroller.client_height());
        let bottom = visible.min(body.max(filters.get_bounding_client_rect().bottom()));
        (left, top, width, bottom - top)
    }

    /// Mark where the dragged column would land.
    fn aim(self) {
        let Some(mut m) = self.moving.get_value() else { return };
        let cells = self.headers();
        let Some(at) = cells.iter().position(|(_, r)| m.x < r.right()).or_else(|| cells.len().checked_sub(1)) else {
            return;
        };
        let target = &cells[at].1;
        let after = m.x > target.left() + target.width() / 2.0;
        m.to = at + usize::from(after);
        self.moving.set_value(Some(m));
        let Some((_, source)) = cells.iter().find(|(c, _)| *c == m.column) else { return };
        let line = if after { target.right() } else { target.left() };
        self.shade.set(Some((self.area(source.left(), source.width()), self.area(line - 2.0, 3.0))));
    }

    /// Scroll sideways while dragging near the left or right edge.
    fn edge_scroll(self) {
        let (Some(m), Some(table)) = (self.moving.get_value(), self.model.table_box.get_untracked()) else { return };
        let rect = table.get_bounding_client_rect();
        let step = if m.x > rect.right() - 50.0 { 14 } else if m.x < rect.left() + 50.0 { -14 } else { 0 };
        if step != 0 {
            table.set_scroll_left(table.scroll_left() + step);
            self.aim();
        }
    }

    fn pointer_move(self, x: f64) {
        if let Some(r) = self.resize.get_value() {
            self.model.manual.update_value(|m| {
                m.insert(r.column);
            });
            self.model.widths.update(|w| w[r.column] = (r.width + x - r.x).max(40.0));
        }
        let Some(mut m) = self.moving.get_value() else { return };
        m.x = x;
        if !m.active {
            if (m.x - m.start).abs() < 5.0 {
                return; // still a click
            }
            m.active = true;
            self.moved.set_value(true);
            if let Some(head) = self.head.get_untracked() {
                let _ = head.set_pointer_capture(m.pointer);
            }
            if let Some(body) = dom::document().body() {
                let _ = body.class_list().add_1("dragging");
            }
            self.edge.set_value(Some(Interval::new(16, move || self.edge_scroll())));
        }
        self.moving.set_value(Some(m));
        self.aim();
    }

    fn end(self, drop: bool) {
        self.resize.set_value(None);
        let Some(m) = self.moving.get_value() else { return };
        self.moving.set_value(None);
        if !m.active {
            return;
        }
        self.edge.update_value(|e| std::mem::drop(e.take()));
        if let Some(head) = self.head.get_untracked() {
            let _ = head.release_pointer_capture(m.pointer);
        }
        if let Some(body) = dom::document().body() {
            let _ = body.class_list().remove_1("dragging");
        }
        self.shade.set(None);
        let (mut order, visible) = self.model.state.with_untracked(|s| (s.order.clone(), s.shown()));
        let before = visible.get(m.to).copied(); // None: after the last one
        if drop && before != Some(m.column) {
            order.retain(|&c| c != m.column);
            let at = match before {
                Some(b) => order.iter().position(|&c| c == b),
                None => visible.iter().rfind(|&&c| c != m.column).and_then(|&last| {
                    order.iter().position(|&c| c == last).map(|i| i + 1)
                }),
            };
            order.insert(at.unwrap_or(order.len()), m.column);
            self.model.set_order(order);
        }
        // Cleared a tick later so the click that follows does not sort.
        Timeout::new(0, move || self.moved.set_value(false)).forget();
    }
}

fn header_cell(model: Model, drag: Drag, c: usize) -> impl IntoView {
    let name = move || {
        model.loads.track();
        model.header(c)
    };
    let label = move || {
        let arrow = model.state.with(|s| match (s.col == Some(c), s.dir > 0) {
            (false, _) => "",
            (true, true) => " ▲",
            (true, false) => " ▼",
        });
        name() + arrow
    };
    view! {
        <span class="th" data-c=c title=name class:chosen=move || model.chosen.with(|s| s.contains(&c))
            style:width=move || format!("{}px", model.widths.with(|w| w.get(c).copied().unwrap_or(0.0)))
            on:pointerdown=move |e: PointerEvent| {
                if e.button() == 0 {
                    let x = f64::from(e.client_x());
                    drag.moving.set_value(Some(Move { column: c, start: x, x, pointer: e.pointer_id(), active: false, to: 0 }));
                }
            }
            on:click=move |_| if !drag.moved.get_value() { model.sort_by(c) }
            on:contextmenu=move |e: MouseEvent| popups::open_column_menu(model, &e, c)>
            {label}
            <input type="checkbox" class="tick" title="Select column"
                prop:checked=move || model.chosen.with(|s| s.contains(&c))
                on:pointerdown=|e: PointerEvent| e.stop_propagation()
                on:click=|e: MouseEvent| e.stop_propagation()
                on:change=move |_| model.chosen.update(|s| if !s.remove(&c) { s.insert(c); })/>
            <i on:click=|e: MouseEvent| e.stop_propagation()
                on:pointerdown=move |e: PointerEvent| {
                    e.stop_propagation();
                    e.prevent_default();
                    let width = model.widths.with_untracked(|w| w[c]);
                    drag.resize.set_value(Some(Resize { column: c, x: f64::from(e.client_x()), width }));
                }></i>
        </span>
    }
}

fn filter_box(model: Model, c: usize) -> impl IntoView {
    let input = NodeRef::<leptos::html::Input>::new();
    let text = move || model.state.with(|s| s.f.get(&c).cloned().unwrap_or_default());
    let reference = move || {
        model.loads.track();
        let value = text();
        model.table.with_value(|t| Filter::parse(&value, &t.header, false).reference)
    };
    let choices = move || {
        model.loads.track();
        model.choices.with_value(|list| list.get(c).is_some_and(Option::is_some))
    };
    let open_lists = move || {
        let Some(input) = input.get_untracked() else { return };
        if !popups::show_suggestions(model, &input, c) {
            let value = input.value();
            let counts = move || model.table.with_value(|t| model.state.with_untracked(|s| count_choices(t, s, c)));
            popups::show_picklist(model, &input, c, &value, counts);
        }
    };
    view! {
        <input node_ref=input placeholder="filter" prop:value=text
            class:pick=choices class:on=move || !text().is_empty() class:ref=reference
            style:width=move || format!("{}px", model.widths.with(|w| w.get(c).copied().unwrap_or(0.0)))
            on:input=move |e| {
                model.set_filter(c, event_target_value(&e));
                open_lists();
                model.apply_soon();
            }
            on:click=move |_| open_lists()
            on:focusout=move |_| popups::close_lists(model)
            on:keydown=move |e: KeyboardEvent| {
                if popups::list_key(model, &e) {
                    return;
                }
                if e.key() == "Escape" {
                    model.set_filter(c, String::new());
                    model.apply();
                }
            }
            on:mouseenter=move |_| popups::tip_soon(model, input)
            on:mouseleave=move |_| popups::hide_tip()
            on:mousedown=move |_| popups::hide_tip()/>
    }
}

#[component]
pub fn Header(model: Model, window: Window) -> impl IntoView {
    let drag = Drag {
        model,
        head: NodeRef::new(),
        filters: NodeRef::new(),
        resize: StoredValue::new(None),
        moving: StoredValue::new(None),
        moved: StoredValue::new(false),
        shade: RwSignal::new(None),
        edge: StoredValue::new_local(None),
    };
    let target = dom::window();
    dom::listen(&target, "pointermove", false, move |e: PointerEvent| drag.pointer_move(f64::from(e.client_x())));
    dom::listen(&target, "pointerup", false, move |_: PointerEvent| drag.end(true));
    dom::listen(&target, "pointercancel", false, move |_: PointerEvent| drag.end(false));
    dom::listen(&target, "keydown", false, move |e: KeyboardEvent| if e.key() == "Escape" { drag.end(false) });

    let shown = Memo::new(move |_| model.state.with(|s| s.shown()));
    let number = move || format!("{}px", window.number_width.get());
    let shade = move |line: bool| {
        move || {
            drag.shade.get().map(|(column, drop)| {
                let (l, t, w, h) = if line { drop } else { column };
                format!("left:{l}px;top:{t}px;width:{w}px;height:{h}px")
            })
        }
    };
    view! {
        <div id="sticky">
            <div id="head" node_ref=drag.head>
                <span class="num" style:width=number on:contextmenu=move |e: MouseEvent| popups::open_table_menu(model, &e)>"#"</span>
                <For each=move || shown.get() key=|c| *c children=move |c| header_cell(model, drag, c)/>
            </div>
            <div id="filters" node_ref=drag.filters>
                <span class="num" style:width=number></span>
                <For each=move || shown.get() key=|c| *c children=move |c| filter_box(model, c)/>
            </div>
        </div>
        <div id="column-shade" hidden=move || drag.shade.with(Option::is_none) style=shade(false)></div>
        <div id="drop-line" hidden=move || drag.shade.with(Option::is_none) style=shade(true)></div>
    }
}
