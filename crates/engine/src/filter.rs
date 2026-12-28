//! A column filter: a test on a cell, and what to highlight in matching cells.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::terms::{has_all, to_terms, Term};
use crate::text::fold;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Mark {
    #[default]
    None,
    Whole,
    Terms(Vec<Term>),
}

#[derive(Clone, Copy)]
enum Compare {
    Greater,
    Less,
    AtLeast,
    AtMost,
}

enum Test {
    Any,
    Numbers(Vec<(Compare, f64)>),
    NotEmpty,
    /// Same as (or, with `not`, different from) another column of the row.
    Column { other: usize, not: bool },
    NotEqual(String),
    Equal(String),
    OneOf(HashSet<String>),
    Without(String),
    Words(Vec<Term>),
}

pub struct Filter {
    test: Test,
    pub mark: Mark,
    pub distinct: bool,
    /// Names an existing column: shown like a link.
    pub reference: bool,
}

static DISTINCT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)^distinct\(\s*(.*?)\s*\)\s*$").unwrap());
static NUMBERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:(?:>=|<=|>|<)\s*-?\d+(?:[.,]\d+)?\s*)+$").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(>=|<=|>|<)\s*(-?\d+(?:[.,]\d+)?)").unwrap());
static COLUMN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(!?)=\s*@(.+?)\s*$").unwrap());

/// A cell as a number, when the whole cell is one.
pub(crate) fn number(value: &str) -> Option<f64> {
    let value = value.trim();
    let word = value.trim_start_matches(['+', '-']);
    // Rust also reads "inf" and "nan" as numbers; product names must not.
    let spelled = word.starts_with(char::is_alphabetic) && word != "Infinity";
    if spelled { None } else { value.parse().ok() }
}

impl Filter {
    fn of(test: Test, mark: Mark) -> Self {
        Self { test, mark, distinct: false, reference: false }
    }

    pub fn parse(text: &str, header: &[String], spaces: bool) -> Self {
        // "distinct()" shows one row per value; "distinct(cr)" first narrows to cells matching "cr".
        if let Some(found) = DISTINCT.captures(text) {
            let inner = &found[1];
            let mut filter = if inner.is_empty() {
                Self::of(Test::Any, Mark::None)
            } else {
                Self::parse(inner, header, spaces)
            };
            filter.distinct = true;
            filter.reference = false;
            return filter;
        }
        // One or more number conditions, all required: ">5", or a range such as ">1 <10".
        if NUMBERS.is_match(text) {
            let tests = NUMBER
                .captures_iter(text)
                .filter_map(|c| {
                    let op = match &c[1] {
                        ">" => Compare::Greater,
                        "<" => Compare::Less,
                        ">=" => Compare::AtLeast,
                        _ => Compare::AtMost,
                    };
                    Some((op, c[2].replace(',', ".").parse().ok()?))
                })
                .collect();
            return Self::of(Test::Numbers(tests), Mark::Whole);
        }
        if text == "!=" {
            return Self::of(Test::NotEmpty, Mark::None);
        }
        if let Some(found) = COLUMN.captures(text) {
            let name = fold(&found[2]);
            if let Some(other) = header.iter().position(|h| fold(h.trim()) == name) {
                let not = &found[1] == "!";
                let mark = if not { Mark::None } else { Mark::Whole };
                return Self { test: Test::Column { other, not }, mark, distinct: false, reference: true };
            }
        }
        if let Some(rest) = text.strip_prefix("!=") {
            return Self::of(Test::NotEqual(fold(rest)), Mark::None);
        }
        if let Some(rest) = text.strip_prefix('=') {
            // "=a|b" matches any of the values (an empty one means empty cells).
            if rest.contains('|') {
                let set = rest.split('|').map(|v| fold(v.trim())).collect();
                return Self::of(Test::OneOf(set), Mark::Whole);
            }
            return Self::of(Test::Equal(fold(rest)), Mark::Whole);
        }
        if let Some(rest) = text.strip_prefix('!') {
            return Self::of(Test::Without(fold(rest)), Mark::None);
        }
        let terms = to_terms(text, spaces);
        Self::of(Test::Words(terms.clone()), Mark::Terms(terms))
    }

    /// The words of a word filter; empty for every other kind.
    pub fn terms(&self) -> &[Term] {
        match &self.mark {
            Mark::Terms(terms) => terms,
            _ => &[],
        }
    }

    pub fn test(&self, value: &str, row: &[String]) -> bool {
        match &self.test {
            Test::Any => true,
            Test::Numbers(tests) => number(value).is_some_and(|v| {
                tests.iter().all(|&(op, n)| match op {
                    Compare::Greater => v > n,
                    Compare::Less => v < n,
                    Compare::AtLeast => v >= n,
                    Compare::AtMost => v <= n,
                })
            }),
            Test::NotEmpty => !value.is_empty(),
            Test::Column { other, not } => {
                (fold(value) == fold(row.get(*other).map_or("", String::as_str))) != *not
            }
            Test::NotEqual(q) => fold(value) != *q,
            Test::Equal(q) => fold(value) == *q,
            Test::OneOf(set) => set.contains(&fold(value.trim())),
            Test::Without(q) => q.is_empty() || !fold(value).contains(q.as_str()),
            Test::Words(terms) => has_all(&fold(value), terms),
        }
    }
}
