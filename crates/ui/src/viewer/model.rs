//! The state of one table and the actions that change it.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashSet};

use csv_lite_api::{Layout, Loaded, Source, ViewState};
use csv_lite_engine::{find_choices, run, Choice, Compare, Outcome, Table};
use gloo_timers::callback::Timeout;
use leptos::html::Div;
use leptos::prelude::*;
use wasm_bindgen::JsValue;

use super::host::{self, Saved};
use super::measure;
use super::popups::Popup;
use super::File;
use crate::dom;

/// A copy button that shows its tick: the row, and the column for a cell.
pub type Copied = Option<(usize, Option<usize>)>;

/// What the right-click menu is about to copy.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Outline {
    #[default]
    None,
    Cell(usize, usize),
    Row(usize),
}

#[derive(Clone, Copy)]
pub struct Model {
    pub file: StoredValue<File>,
    pub sheet: usize,
    pub sheets: RwSignal<Vec<String>>,
    pub table: StoredValue<Table>,
    pub choices: StoredValue<Vec<Option<Vec<Choice>>>>,
    pub state: RwSignal<ViewState>,
    pub out: RwSignal<Outcome>,
    /// Counts the changes of `out` and of the columns, so rows are drawn again.
    pub version: RwSignal<u32>,
    /// Counts the reads of the file.
    pub loads: RwSignal<u32>,
    pub status: RwSignal<Option<String>>,
    pub widths: RwSignal<Vec<f64>>,
    /// Columns the user resized by hand; they keep their width.
    pub manual: StoredValue<HashSet<usize>>,
    /// "Don't clip cells".
    pub fit: RwSignal<bool>,
    pub selected: RwSignal<Option<(usize, usize)>>,
    /// The double-clicked cell, shown without "…" shortening.
    pub unclipped: RwSignal<Option<(usize, usize)>>,
    /// Columns ticked in the header.
    pub chosen: RwSignal<BTreeSet<usize>>,
    pub popup: RwSignal<Popup>,
    pub outline: RwSignal<Outline>,
    pub copied: RwSignal<Copied>,
    pub help: RwSignal<bool>,
    /// The box around the whole table, which scrolls sideways.
    pub table_box: NodeRef<Div>,
    /// The rows, which scroll up and down.
    pub scroller: NodeRef<Div>,
    /// Vertical scroll position, visible height and total height of the rows.
    pub scroll: RwSignal<(f64, f64, f64)>,
    debounce: StoredValue<Option<Timeout>, LocalStorage>,
}

/// The browser's collator. Each cell is turned into a JavaScript string once, when first compared.
fn collator<'a>(values: &[&'a str]) -> Compare<'a> {
    let options = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&options, &"numeric".into(), &true.into());
    let _ = js_sys::Reflect::set(&options, &"sensitivity".into(), &"base".into());
    let compare = js_sys::Intl::Collator::new(&js_sys::Array::new(), &options).compare();
    let values = values.to_vec();
    let strings: Vec<OnceCell<JsValue>> = values.iter().map(|_| OnceCell::new()).collect();
    Box::new(move |a, b| {
        let string = |i: usize| strings[i].get_or_init(|| JsValue::from_str(values[i]));
        let result = compare.call2(&JsValue::UNDEFINED, string(a), string(b));
        result.ok().and_then(|v| v.as_f64()).unwrap_or(0.0).total_cmp(&0.0)
    })
}

/// A number with thousands separators, as the reader writes them.
pub fn count(n: usize) -> String {
    let language = dom::window().navigator().language().unwrap_or_else(|| "en-US".into());
    js_sys::Number::from(n as f64).to_locale_string(&language).into()
}

impl Model {
    pub fn new(file: File) -> Self {
        let key = format!("csv-lite:{}", file.id);
        let sheet: usize = dom::stored(&format!("{key}:sheet")).unwrap_or(0);
        // The tab's own state wins until the file is opened again (a new stamp).
        let state = host::read_state(file.source, &format!("{key}:{sheet}"))
            .filter(|saved| saved.stamp == file.stamp)
            .map(|saved| saved.state)
            .or_else(|| serde_json::from_value(file.state.clone()).ok())
            .unwrap_or_default();
        Self {
            file: StoredValue::new(file),
            sheet,
            sheets: RwSignal::new(Vec::new()),
            table: StoredValue::new(Table::default()),
            choices: StoredValue::new(Vec::new()),
            state: RwSignal::new(state),
            out: RwSignal::new(Outcome::default()),
            version: RwSignal::new(0),
            loads: RwSignal::new(0),
            status: RwSignal::new(Some("Loading…".into())),
            widths: RwSignal::new(Vec::new()),
            manual: StoredValue::new(HashSet::new()),
            fit: RwSignal::new(false),
            selected: RwSignal::new(None),
            unclipped: RwSignal::new(None),
            chosen: RwSignal::new(BTreeSet::new()),
            popup: RwSignal::new(Popup::None),
            outline: RwSignal::new(Outline::None),
            copied: RwSignal::new(None),
            help: RwSignal::new(false),
            table_box: NodeRef::new(),
            scroller: NodeRef::new(),
            scroll: RwSignal::new((0.0, 0.0, 0.0)),
            debounce: StoredValue::new_local(None),
        }
    }

    fn key(&self) -> String {
        format!("csv-lite:{}", self.file.with_value(|f| f.id.clone()))
    }

    /// The address of a request about this file.
    pub fn url(&self, route: &str) -> String {
        self.file.with_value(|f| format!("{route}?id={}", f.id))
    }

    pub fn header(&self, c: usize) -> String {
        self.table.with_value(|t| t.header.get(c).cloned().unwrap_or_default())
    }

    fn header_key(&self) -> String {
        self.table.with_value(|t| serde_json::to_string(&t.header).unwrap_or_default())
    }

    pub fn value(&self, r: usize, c: usize) -> String {
        self.table.with_value(|t| t.rows.get(r).map_or_else(String::new, |_| t.cell(r, c).to_string()))
    }

    pub fn source(self) -> Source {
        self.file.with_value(|f| f.source)
    }

    pub fn name(self) -> String {
        self.file.with_value(|f| f.name.clone())
    }

    /// Read the file, or ask the extension to send it.
    pub fn load(self) {
        let name = self.name();
        match self.source() {
            Source::Editor => host::tell(&serde_json::json!({ "type": "ready" })),
            Source::Server => {
                let url = format!("{}&sheet={}", self.url("data"), self.sheet);
                wasm_bindgen_futures::spawn_local(async move { self.receive(host::fetch_rows(&url).await) });
            }
            Source::Files => {
                let url = self.url("data");
                wasm_bindgen_futures::spawn_local(async move { self.receive(host::fetch_file(&name, &url).await) });
            }
        }
    }

    pub fn receive(self, loaded: Result<Loaded, String>) {
        match loaded {
            Ok(data) => self.show(data),
            Err(error) => self.status.set(Some(format!("Could not read file: {error}"))),
        }
    }

    fn show(self, mut data: Loaded) {
        let header = if data.rows.is_empty() { Vec::new() } else { data.rows.remove(0) };
        let mut table = Table { header, rows: data.rows };
        let columns = table.rows.iter().map(Vec::len).chain([table.header.len()]).max().unwrap_or(0);
        table.header.resize(columns, String::new());
        self.table.set_value(table);
        let key = self.header_key();
        self.state.update(|state| {
            state.col = state.col.filter(|&c| c < columns);
            state.f.retain(|&c, _| c < columns);
            // Display order of the columns; everything else uses the file's column numbers.
            // The saved order applies to every file with this header row.
            state.order = match data.layout.orders.get(&key) {
                Some(order) if order.len() == columns && order.iter().all(|&c| c < columns) => order.clone(),
                _ => (0..columns).collect(),
            };
            state.hidden = data.layout.hidden.get(&key).cloned().unwrap_or_default();
            state.hidden.retain(|&c| c < columns);
        });
        self.chosen.update(BTreeSet::clear);
        self.manual.update_value(HashSet::clear);
        self.popup.set(Popup::None);
        self.selected.set(None);
        self.fit.set(data.layout.fit);
        self.sheets.set(if data.sheets.len() < 2 { Vec::new() } else { data.sheets });
        self.choices.set_value(self.table.with_value(find_choices));
        self.widths.set((0..columns).map(|c| measure::sample(self, c)).collect());
        let (top, left) = self.state.with_untracked(|s| (s.top, s.left));
        self.status.set(None);
        self.loads.update(|n| *n += 1);
        self.refresh();
        // After drawing: the rows have their height, so the scroll position is not clamped.
        dom::after_draw(move || {
            if let Some(scroller) = self.scroller.get_untracked() {
                scroller.set_scroll_top(top as i32);
            }
            if let Some(table) = self.table_box.get_untracked() {
                table.set_scroll_left(left as i32);
            }
            self.measure_scroll();
        });
    }

    /// Work out the visible rows again.
    pub fn refresh(self) {
        let outcome = self.table.with_value(|t| self.state.with_untracked(|s| run(t, s, collator)));
        self.out.set(outcome);
        self.version.update(|v| *v += 1);
        dom::after_draw(move || self.measure_scroll());
    }

    /// After a change of search or filters: from the top again.
    pub fn apply(self) {
        self.debounce.update_value(|t| drop(t.take()));
        self.refresh();
        if let Some(scroller) = self.scroller.get_untracked() {
            scroller.set_scroll_top(0);
        }
        self.save();
    }

    /// `apply` once typing pauses.
    pub fn apply_soon(self) {
        self.debounce.set_value(Some(Timeout::new(200, move || self.apply())));
    }

    pub fn measure_scroll(self) {
        let Some(s) = self.scroller.get_untracked() else { return };
        let now = (f64::from(s.scroll_top()), f64::from(s.client_height()), f64::from(s.scroll_height()));
        if self.scroll.get_untracked() != now {
            self.scroll.set(now);
        }
    }

    pub fn save(self) {
        let (Some(scroller), Some(table)) = (self.scroller.get_untracked(), self.table_box.get_untracked()) else {
            return;
        };
        if self.status.with_untracked(Option::is_some) {
            return; // nothing shown yet: keep what was saved
        }
        let mut state = self.state.get_untracked();
        state.top = f64::from(scroller.scroll_top());
        state.left = f64::from(table.scroll_left());
        self.state.update_untracked(|s| (s.top, s.left) = (state.top, state.left));
        let stamp = self.file.with_value(|f| f.stamp);
        host::write_state(self.source(), &format!("{}:{}", self.key(), self.sheet), &Saved { stamp, state });
    }

    /// Each sheet keeps its own search, filters and scroll position.
    pub fn open_sheet(self, sheet: usize) {
        dom::store(&format!("{}:sheet", self.key()), &sheet);
        let _ = dom::window().location().reload();
    }

    pub fn set_filter(self, c: usize, text: String) {
        self.state.update(|s| {
            if text.is_empty() {
                s.f.remove(&c);
            } else {
                s.f.insert(c, text);
            }
        });
    }

    pub fn clear_filters(self) {
        self.state.update(|s| {
            s.f.clear();
            s.q.clear();
        });
        self.apply();
    }

    /// Click a header to sort: ascending, descending, file order.
    pub fn sort_by(self, c: usize) {
        self.state.update(|s| {
            if s.col != Some(c) {
                (s.col, s.dir) = (Some(c), 1);
            } else if s.dir == 1 {
                s.dir = -1;
            } else {
                s.col = None;
            }
        });
        self.refresh();
        self.save();
    }

    fn save_layout(self, change: Layout) {
        host::save_layout(self.source(), &change);
    }

    pub fn set_order(self, order: Vec<usize>) {
        let moved = order.iter().enumerate().any(|(i, &c)| i != c);
        self.save_layout(Layout::Order { key: self.header_key(), order: moved.then(|| order.clone()) });
        self.state.update(|s| s.order = order);
        self.refresh();
        self.save();
    }

    pub fn reset_order(self) {
        let columns = self.table.with_value(|t| t.header.len());
        self.set_order((0..columns).collect());
    }

    pub fn set_hidden(self, list: Vec<usize>) {
        self.chosen.update(BTreeSet::clear);
        // A filter or sort on a hidden column would change the rows out of sight.
        self.state.update(|s| {
            for c in &list {
                s.f.remove(c);
            }
            s.col = s.col.filter(|c| !list.contains(c));
            s.hidden = list.clone();
        });
        if self.selected.get_untracked().is_some_and(|(_, c)| list.contains(&c)) {
            self.selected.set(None);
        }
        let hidden = (!list.is_empty()).then_some(list);
        self.save_layout(Layout::Hidden { key: self.header_key(), hidden });
        self.refresh();
        self.save();
    }

    /// At least one column always stays.
    pub fn can_hide(self, count: usize) -> bool {
        count < self.state.with_untracked(|s| s.shown().len())
    }

    pub fn hide(self, list: Vec<usize>) {
        if self.can_hide(list.len()) {
            let mut hidden = self.state.with_untracked(|s| s.hidden.clone());
            hidden.extend(list);
            self.set_hidden(hidden);
        }
    }

    pub fn show_distinct(self, c: usize) {
        self.set_filter(c, "distinct()".into());
        self.apply();
    }

    pub fn set_fit(self, on: bool) {
        self.fit.set(on);
        self.save_layout(Layout::Fit { on });
        self.widths.update(|widths| {
            for (c, width) in widths.iter_mut().enumerate() {
                if !self.manual.with_value(|m| m.contains(&c)) {
                    *width = measure::sample(self, c);
                }
            }
        });
        self.save();
    }

    /// Tab-separated, in the order shown, so it pastes into spreadsheet columns.
    pub fn row_text(self, r: usize) -> String {
        let cells = self.state.with_untracked(ViewState::shown).into_iter().map(|c| {
            let v = self.value(r, c);
            if v.contains(['\t', '\r', '\n']) || v.starts_with('"') {
                format!("\"{}\"", v.replace('"', "\"\""))
            } else {
                v
            }
        });
        cells.collect::<Vec<_>>().join("\t")
    }

    pub fn copy(self, text: &str) {
        host::copy(self.source(), text);
    }

    /// Copy, and show a tick on the button that did it.
    pub fn copy_with_tick(self, text: &str, at: Copied) {
        self.copy(text);
        self.copied.set(at);
        Timeout::new(900, move || self.copied.set(None)).forget();
    }
}
