//! A query split into words, and finding them in folded text.

use std::sync::LazyLock;

use regex::Regex;

use crate::text::fold;

const UNITS: &str = "ml|cl|mg|mcg|kg|gr|g|l";

#[derive(Clone, Debug, PartialEq)]
pub enum Term {
    /// A word or phrase; `start` / `end` require a word edge there.
    Word { text: String, start: bool, end: bool },
    /// A size such as 30ml: also finds "30 ml", but not "130ml".
    Size { number: String, unit: String },
}

fn in_word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

impl Term {
    /// The length of the match beginning at byte `at`, if there is one.
    fn match_at(&self, text: &str, at: usize) -> Option<usize> {
        let before = text[..at].chars().next_back();
        let rest = &text[at..];
        match self {
            Term::Word { text: word, start, end } => {
                let found = rest.starts_with(word.as_str())
                    && !(*start && in_word(before))
                    && !(*end && in_word(rest[word.len()..].chars().next()));
                found.then_some(word.len())
            }
            Term::Size { number, unit } => {
                if before.is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',') {
                    return None;
                }
                let mut chars = rest.chars();
                for wanted in number.chars() {
                    let c = chars.next()?;
                    let separator = |c| c == '.' || c == ',';
                    if c != wanted && !(separator(c) && separator(wanted)) {
                        return None;
                    }
                }
                let after = chars.as_str().trim_start_matches(' ').strip_prefix(unit.as_str())?;
                (!after.starts_with(|c: char| c.is_ascii_lowercase())).then(|| rest.len() - after.len())
            }
        }
    }

    /// The first match at or after byte `from`.
    fn next(&self, text: &str, mut from: usize) -> Option<(usize, usize)> {
        // Every match begins with the word, or with the first digit of the size.
        let needle = match self {
            Term::Word { text: word, .. } => word.as_str(),
            Term::Size { number, .. } => &number[..1],
        };
        loop {
            let at = from + text[from..].find(needle)?;
            if let Some(len) = self.match_at(text, at) {
                return Some((at, at + len));
            }
            from = at + text[at..].chars().next()?.len_utf8();
        }
    }

    pub fn found_in(&self, folded: &str) -> bool {
        self.next(folded, 0).is_some()
    }

    /// Every match, without overlaps.
    pub fn matches<'a>(&'a self, folded: &'a str) -> impl Iterator<Item = (usize, usize)> + 'a {
        let mut from = 0;
        std::iter::from_fn(move || {
            let (start, end) = self.next(folded, from)?;
            from = end;
            Some((start, end))
        })
    }
}

pub fn has_all(folded: &str, terms: &[Term]) -> bool {
    terms.iter().all(|t| t.found_in(folded))
}

/// How many of the terms occur.
pub fn hits(folded: &str, terms: &[Term]) -> usize {
    terms.iter().filter(|t| t.found_in(folded)).count()
}

static SPACED_SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(\d)\s+({UNITS})")).unwrap());
static SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"^(\d+(?:[.,]\d+)?)({UNITS})$")).unwrap());
static TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]*)"?|[^\s"]+"#).unwrap());

/// "30 ml" becomes "30ml", unless more letters or digits follow the unit.
fn join_sizes(text: &str) -> String {
    let mut out = String::new();
    let mut copied = 0;
    for found in SPACED_SIZE.captures_iter(text) {
        let all = found.get(0).unwrap();
        if text[all.end()..].starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) {
            continue;
        }
        out.push_str(&text[copied..all.start()]);
        out.push_str(&found[1]);
        out.push_str(&found[2]);
        copied = all.end();
    }
    out.push_str(&text[copied..]);
    out
}

/// One term per word; all must be found, in any order. "Quoted words" stay together.
pub fn to_terms(query: &str, spaces: bool) -> Vec<Term> {
    let text = join_sizes(&fold(query));
    // "Spaces count": a space before the whole query starts a word, one after it ends a word.
    let lead = spaces && query.starts_with(char::is_whitespace);
    let trail = spaces && query.ends_with(char::is_whitespace);
    let tokens: Vec<_> = TOKEN.captures_iter(&text).collect();
    let last = tokens.len().saturating_sub(1);
    tokens
        .iter()
        .enumerate()
        .filter_map(|(i, token)| {
            let quoted = token.get(1);
            if quoted.is_none() {
                if let Some(size) = SIZE.captures(&token[0]) {
                    return Some(Term::Size { number: size[1].into(), unit: size[2].into() });
                }
            }
            let raw = quoted.map_or(&token[0], |m| m.as_str());
            let word = raw.trim();
            if word.is_empty() {
                return None;
            }
            // A space inside quotes is a word edge. A single letter is always on its own.
            let mut chars = word.chars();
            let alone = chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none();
            Some(Term::Word {
                text: word.into(),
                start: alone || raw.starts_with(char::is_whitespace) || (lead && i == 0),
                end: alone || raw.ends_with(char::is_whitespace) || (trail && i == last),
            })
        })
        .collect()
}
