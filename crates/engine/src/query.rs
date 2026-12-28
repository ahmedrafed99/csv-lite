//! Which rows to show and in what order: search, column filters, ranking, distinct and sort.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use csv_lite_api::ViewState;

use crate::expr::Expr;
use crate::filter::{number, Filter, Mark};
use crate::terms::{has_all, hits, to_terms, Term};
use crate::text::fold;

#[derive(Default)]
pub struct Table {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl Table {
    pub fn cell(&self, r: usize, c: usize) -> &str {
        self.rows[r].get(c).map_or("", String::as_str)
    }
}

/// What to highlight.
#[derive(Default, Clone)]
pub struct Marks {
    pub all: Vec<Term>,
    pub cols: BTreeMap<usize, Mark>,
}

#[derive(Default, Clone)]
pub struct Outcome {
    /// Indexes of the rows to show, in order.
    pub view: Vec<usize>,
    pub marks: Marks,
    /// distinct(): the column, and how many rows each shown row stands for.
    pub distinct: Option<(usize, HashMap<usize, usize>)>,
    /// Best matches first.
    pub ranked: bool,
    pub filtered: bool,
    /// The search box holds a column comparison / an unknown column name.
    pub expr: bool,
    pub bad: bool,
}

/// The row's text the search box looks in: every column that is not hidden.
pub(crate) fn searched(row: &[String], hidden: &HashSet<usize>) -> String {
    let mut text = String::with_capacity(row.iter().map(|v| v.len() + 1).sum());
    for (c, value) in row.iter().enumerate() {
        if hidden.is_empty() || !hidden.contains(&c) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(value);
        }
    }
    if text.is_ascii() {
        text.make_ascii_lowercase();
        text
    } else {
        fold(&text)
    }
}

/// The parsed search box and column filters.
pub(crate) struct Query {
    pub expr: Option<Expr>,
    pub terms: Vec<Term>,
    pub filters: Vec<(usize, Filter)>,
}

impl Query {
    pub fn parse(header: &[String], state: &ViewState) -> Self {
        let expr = Expr::parse(&state.q, header);
        let terms = if matches!(expr, Some(Expr::Test(_))) { Vec::new() } else { to_terms(&state.q, state.spaces) };
        let filters = state
            .f
            .iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(&c, text)| (c, Filter::parse(text, header, state.spaces)))
            .collect();
        Self { expr, terms, filters }
    }

    pub fn passes_expr(&self, row: &[String]) -> bool {
        match &self.expr {
            Some(Expr::Test(test)) => test.test(row),
            _ => true,
        }
    }
}

pub(crate) fn cell(row: &[String], c: usize) -> &str {
    row.get(c).map_or("", String::as_str)
}

/// Orders two of the values it was made for, by their positions.
pub type Compare<'a> = Box<dyn Fn(usize, usize) -> Ordering + 'a>;

/// `collate` prepares a comparison of cells as text (the browser's collator, numbers inside text included).
pub fn run(table: &Table, state: &ViewState, collate: impl for<'a> Fn(&[&'a str]) -> Compare<'a>) -> Outcome {
    let query = Query::parse(&table.header, state);
    // Unticked "Match all words": a row needs only one of the words, and scores
    // one point for each word it contains (in the search and in word filters).
    let loose = !state.all;
    let hidden: HashSet<usize> = state.hidden.iter().copied().collect();
    let mut scores = vec![0usize; table.rows.len()];
    let mut view = Vec::new();
    'rows: for (i, row) in table.rows.iter().enumerate() {
        if !query.passes_expr(row) {
            continue;
        }
        let mut score = 0;
        for (c, filter) in &query.filters {
            let value = cell(row, *c);
            if loose && !filter.terms().is_empty() {
                let n = hits(&fold(value), filter.terms());
                if n == 0 {
                    continue 'rows;
                }
                score += n;
            } else if !filter.test(value, row) {
                continue 'rows;
            }
        }
        if !query.terms.is_empty() {
            let text = searched(row, &hidden);
            if loose {
                let n = hits(&text, &query.terms);
                if n == 0 {
                    continue;
                }
                score += n;
            } else if !has_all(&text, &query.terms) {
                continue;
            }
        }
        view.push(i);
        scores[i] = score;
    }

    // Best matches first, unless a column is being sorted.
    let ranked = loose
        && state.col.is_none()
        && (query.terms.len() > 1 || query.filters.iter().any(|(_, f)| f.terms().len() > 1));
    if ranked {
        rank(table, &query, &hidden, &scores, &mut view);
    }

    // distinct(): keep the first row of each value; the most common values come first.
    let mut distinct = None;
    if let Some(c) = query.filters.iter().find(|(_, f)| f.distinct).map(|(c, _)| *c) {
        let mut first: HashMap<String, usize> = HashMap::new();
        let mut counts: HashMap<usize, usize> = HashMap::new();
        let mut kept = Vec::new();
        for &i in &view {
            let row = *first.entry(fold(table.cell(i, c).trim())).or_insert_with(|| {
                kept.push(i);
                i
            });
            *counts.entry(row).or_insert(0) += 1;
        }
        view = kept;
        if state.col.is_none() && !ranked {
            view.sort_by(|a, b| counts[b].cmp(&counts[a]).then(a.cmp(b)));
        }
        distinct = Some((c, counts));
    }

    if let Some(col) = state.col {
        let values: Vec<&str> = view.iter().map(|&r| table.cell(r, col)).collect();
        let numbers: Vec<Option<f64>> = values.iter().map(|v| number(v)).collect();
        let compare = collate(&values);
        let mut order: Vec<usize> = (0..view.len()).collect();
        order.sort_by(|&a, &b| {
            let (x, y) = (values[a], values[b]);
            if x.is_empty() || y.is_empty() {
                return x.is_empty().cmp(&y.is_empty()); // empty cells always last
            }
            let found = match (numbers[a], numbers[b]) {
                (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                _ => compare(a, b),
            };
            if state.dir < 0 { found.reverse() } else { found }
        });
        view = order.into_iter().map(|i| view[i]).collect();
    }

    let test = matches!(query.expr, Some(Expr::Test(_)));
    Outcome {
        view,
        filtered: !query.terms.is_empty() || !query.filters.is_empty() || test,
        expr: test,
        bad: matches!(query.expr, Some(Expr::Bad)),
        ranked,
        distinct,
        marks: Marks {
            all: query.terms,
            cols: query.filters.into_iter().map(|(c, f)| (c, f.mark)).collect(),
        },
    }
}

/// Rows with equally many words: the one with the rarer words comes first,
/// so "doliprane" outranks "500mg" when only one of them is found.
fn rank(table: &Table, query: &Query, hidden: &HashSet<usize>, scores: &[usize], view: &mut [usize]) {
    // Each word with where it is looked for: None is the whole row.
    let mut words: Vec<(Option<usize>, &Term)> = query.terms.iter().map(|t| (None, t)).collect();
    for (c, filter) in &query.filters {
        words.extend(filter.terms().iter().map(|t| (Some(*c), t)));
    }
    let mut found = vec![false; view.len() * words.len()];
    let mut rows_with = vec![0usize; words.len()];
    for (k, &i) in view.iter().enumerate() {
        let row = &table.rows[i];
        let whole = searched(row, hidden);
        for (j, (column, term)) in words.iter().enumerate() {
            let hit = match column {
                None => term.found_in(&whole),
                Some(c) => term.found_in(&fold(cell(row, *c))),
            };
            if hit {
                found[k * words.len() + j] = true;
                rows_with[j] += 1;
            }
        }
    }
    let mut rarity = vec![0f64; table.rows.len()];
    for (k, &i) in view.iter().enumerate() {
        for j in 0..words.len() {
            if found[k * words.len() + j] {
                rarity[i] += (1.0 + view.len() as f64 / rows_with[j] as f64).ln();
            }
        }
    }
    view.sort_by(|&a, &b| scores[b].cmp(&scores[a]).then(rarity[b].total_cmp(&rarity[a])).then(a.cmp(&b)));
}
