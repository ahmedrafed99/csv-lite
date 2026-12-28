//! A cell value cut into plain and highlighted pieces.

use crate::filter::Mark;
use crate::query::Marks;
use crate::terms::Term;
use crate::text::fold;

#[derive(Debug, PartialEq)]
pub struct Segment {
    pub text: String,
    pub marked: bool,
}

/// Byte ranges in the original string where any of the terms occurs.
fn find<'a>(value: &str, terms: impl Iterator<Item = &'a Term>) -> Vec<(usize, usize)> {
    let mut folded = String::new();
    let mut at = Vec::new(); // folded byte position -> original byte position
    for (i, c) in value.char_indices() {
        let piece = fold(c.encode_utf8(&mut [0; 4]));
        at.resize(at.len() + piece.len(), i);
        folded.push_str(&piece);
    }
    at.push(value.len());
    let next_char = |i: usize| i + value[i..].chars().next().map_or(0, char::len_utf8);
    terms
        .flat_map(|term| term.matches(&folded))
        .map(|(start, end)| (at[start], at[end].max(next_char(at[end - 1]))))
        .collect()
}

/// `fit` is how many characters are visible; a match past that is scrolled into view.
pub fn segments(value: &str, column: usize, marks: &Marks, fit: Option<usize>) -> Vec<Segment> {
    let plain = |text: &str| Segment { text: text.into(), marked: false };
    let mut found = Vec::new();
    if !value.is_empty() {
        let own = marks.cols.get(&column);
        if own == Some(&Mark::Whole) {
            found.push((0, value.len()));
        }
        let own_terms: &[Term] = match own {
            Some(Mark::Terms(terms)) => terms,
            _ => &[],
        };
        if !own_terms.is_empty() || !marks.all.is_empty() {
            found.extend(find(value, own_terms.iter().chain(&marks.all)));
        }
    }
    if found.is_empty() {
        return vec![plain(value)];
    }
    found.sort_by_key(|&(start, _)| start);
    let mut out = Vec::new();
    let mut pos = 0;
    if let Some(fit) = fit {
        if fit > 0 && value[..found[0].1].chars().count() > fit {
            // Start a few characters before the first match.
            pos = value[..found[0].0].char_indices().rev().nth(5).map_or(0, |(i, _)| i);
            out.push(plain("…"));
        }
    }
    for (start, end) in found {
        if end <= pos {
            continue;
        }
        let from = start.max(pos);
        out.push(plain(&value[pos..from]));
        out.push(Segment { text: value[from..end].into(), marked: true });
        pos = end;
    }
    out.push(plain(&value[pos..]));
    out.retain(|s| !s.text.is_empty());
    out
}
