//! Columns with few repeated values (a type, a category) get a list of those values to tick.

use std::collections::{HashMap, HashSet};

use csv_lite_api::ViewState;

use crate::query::{cell, searched, Query, Table};
use crate::terms::{has_all, hits};
use crate::text::fold;

const MAX_CHOICES: usize = 300;

#[derive(Clone)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

/// Per column: its values, or None when there are too many (or too few) to list.
pub fn find_choices(table: &Table) -> Vec<Option<Vec<Choice>>> {
    (0..table.header.len())
        .map(|c| {
            let mut seen = HashSet::new();
            let mut list = Vec::new();
            for row in &table.rows {
                let value = cell(row, c);
                if value.contains('|') {
                    return None;
                }
                let key = fold(value.trim());
                if seen.insert(key.clone()) {
                    if list.len() >= MAX_CHOICES {
                        return None;
                    }
                    list.push(Choice { key, label: value.trim().to_string() });
                }
            }
            (list.len() >= 2 && list.len() * 20 <= table.rows.len()).then_some(list)
        })
        .collect()
}

/// A filter that lists values: empty, "=a" or "=a|b", not a column reference.
fn is_values(text: &str) -> bool {
    text.strip_prefix('=').is_some_and(|rest| !rest.starts_with('@'))
}

/// The values currently ticked in a filter.
pub fn ticked(text: &str) -> HashSet<String> {
    if !is_values(text) {
        return HashSet::new();
    }
    text[1..].split('|').map(|v| fold(v.trim())).collect()
}

/// How many rows have each value of column `c`, given the search and the other filters.
pub fn count_choices(table: &Table, state: &ViewState, c: usize) -> HashMap<String, usize> {
    let mut query = Query::parse(&table.header, state);
    query.filters.retain(|(col, _)| *col != c);
    let hidden: HashSet<usize> = state.hidden.iter().copied().collect();
    let mut counts = HashMap::new();
    for row in &table.rows {
        if !query.passes_expr(row) || !query.filters.iter().all(|(col, f)| f.test(cell(row, *col), row)) {
            continue;
        }
        if !query.terms.is_empty() {
            let text = searched(row, &hidden);
            let found = if state.all { has_all(&text, &query.terms) } else { hits(&text, &query.terms) > 0 };
            if !found {
                continue;
            }
        }
        *counts.entry(fold(cell(row, c).trim())).or_insert(0) += 1;
    }
    counts
}

/// The values to list under a filter reading `text`, most frequent first.
/// None when the text is not a values filter, so no list is shown.
pub fn pick_list(choices: &[Choice], counts: &HashMap<String, usize>, text: &str) -> Option<Vec<(Choice, usize)>> {
    if !text.is_empty() && !is_values(text) {
        return None;
    }
    // Typing after the last "|" narrows the list: "=cr" shows the values containing "cr".
    let part = if is_values(text) { fold(text[1..].rsplit('|').next().unwrap_or("").trim()) } else { String::new() };
    let mut list: Vec<(Choice, usize)> = choices
        .iter()
        .filter(|x| part.is_empty() || x.key.contains(&part))
        .map(|x| (x.clone(), counts.get(&x.key).copied().unwrap_or(0)))
        .collect();
    list.sort_by(|a, b| b.1.cmp(&a.1));
    Some(list)
}

/// The filter text after ticking or unticking `key`, keeping the list's order.
pub fn toggle(choices: &[Choice], text: &str, key: &str) -> String {
    let mut on = ticked(text);
    if !on.remove(key) {
        on.insert(key.to_string());
    }
    let labels: Vec<&str> = choices.iter().filter(|x| on.contains(&x.key)).map(|x| x.label.as_str()).collect();
    if labels.is_empty() { String::new() } else { format!("={}", labels.join("|")) }
}
