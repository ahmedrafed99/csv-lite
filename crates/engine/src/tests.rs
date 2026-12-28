use csv_lite_api::ViewState;

use crate::terms::{to_terms, Term};
use crate::*;

fn table(header: &str, rows: &[&str]) -> Table {
    let split = |line: &str| line.split(';').map(String::from).collect::<Vec<_>>();
    Table { header: split(header), rows: rows.iter().map(|r| split(r)).collect() }
}

fn products() -> Table {
    table(
        "name;brand;price;copy",
        &[
            "Crème solaire 50 ml;Avene;12;Avene",
            "Gel 130ml;Bioderma;8;other",
            "Doliprane 500mg;Sanofi;2;",
            "Serum 30ml PF;Avene;25;Avene",
        ],
    )
}

fn by_bytes<'a>(values: &[&'a str]) -> Compare<'a> {
    let values = values.to_vec();
    Box::new(move |a, b| values[a].cmp(values[b]))
}

fn shown(state: ViewState) -> Vec<usize> {
    run(&products(), &state, by_bytes).view
}

fn search(q: &str) -> Vec<usize> {
    shown(ViewState { q: q.into(), ..Default::default() })
}

fn filter(c: usize, text: &str) -> Vec<usize> {
    shown(ViewState { f: [(c, text.to_string())].into(), ..Default::default() })
}

#[test]
fn words_accents_sizes_and_quotes() {
    assert_eq!(search("solaire creme"), [0]);
    assert_eq!(search("50ml"), [0]);
    assert_eq!(search("30 ml"), [3]); // not "130ml"
    assert_eq!(search("\"creme solaire\""), [0]);
    assert_eq!(search("\" pf\""), [3]);
    assert_eq!(search("p"), Vec::<usize>::new()); // a single letter is a word of its own
}

#[test]
fn column_filters() {
    assert_eq!(filter(2, ">5 <20"), [0, 1]);
    assert_eq!(filter(1, "=avene"), [0, 3]);
    assert_eq!(filter(1, "=avene|sanofi"), [0, 2, 3]);
    assert_eq!(filter(1, "!=avene"), [1, 2]);
    assert_eq!(filter(1, "!bio"), [0, 2, 3]);
    assert_eq!(filter(3, "!="), [0, 1, 3]);
    assert_eq!(filter(3, "="), [2]);
    assert_eq!(filter(1, "=@copy"), [0, 3]);
    assert_eq!(filter(1, "!=@copy"), [1, 2]);
    assert_eq!(filter(1, "distinct()"), [0, 1, 2]); // Avene (2 rows) first
}

#[test]
fn column_comparison_in_the_search_box() {
    assert_eq!(search("brand = copy"), [0, 3]);
    assert_eq!(search("name[1] != brand[1]"), [0, 1, 2, 3]);
    assert!(run(&products(), &ViewState { q: "nope[1] = brand".into(), ..Default::default() }, by_bytes).bad);
}

#[test]
fn any_word_ranks_the_best_first() {
    let state = ViewState { q: "avene serum".into(), all: false, ..Default::default() };
    assert_eq!(shown(state), [3, 0]);
}

#[test]
fn sorting_puts_empty_cells_last_both_ways() {
    let by = |dir| shown(ViewState { col: Some(3), dir, ..Default::default() });
    assert_eq!(by(1), [0, 3, 1, 2]);
    assert_eq!(by(-1), [1, 0, 3, 2]);
}

#[test]
fn highlights_the_accented_original() {
    let marks = Marks { all: to_terms("creme", false), cols: Default::default() };
    let parts = segments("La Crème", 0, &marks, None);
    assert_eq!(parts.iter().map(|p| (p.text.as_str(), p.marked)).collect::<Vec<_>>(), [("La ", false), ("Crème", true)]);
}

#[test]
fn spaces_count_makes_word_edges() {
    assert_eq!(to_terms(" gel", true), [Term::Word { text: "gel".into(), start: true, end: false }]);
}

#[test]
fn ticking_values() {
    let list = [Choice { key: "gel".into(), label: "Gel".into() }, Choice { key: "cream".into(), label: "Cream".into() }];
    assert_eq!(toggle(&list, "", "cream"), "=Cream");
    assert_eq!(toggle(&list, "=Cream", "gel"), "=Gel|Cream");
    assert_eq!(toggle(&list, "=Cream", "cream"), "");
}
