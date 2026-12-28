//! A row test typed in the search box: "name[1] = matched_name[1]" (or "!=").

use std::sync::LazyLock;

use regex::Regex;

use crate::text::fold;

/// `[n]` is the nth word (1-based, negative counts from the end); without it, the whole cell.
struct Operand {
    column: usize,
    word: Option<i64>,
}

impl Operand {
    fn value(&self, row: &[String]) -> Option<String> {
        let value = row.get(self.column).map_or("", String::as_str).trim();
        let found = match self.word {
            None => value,
            Some(n) => {
                let words: Vec<_> = value.split_whitespace().collect();
                let at = match n {
                    0 => return None,
                    n if n > 0 => n - 1,
                    n => words.len() as i64 + n,
                };
                words.into_iter().nth(usize::try_from(at).ok()?)?
            }
        };
        (!found.is_empty()).then(|| fold(found))
    }
}

pub enum Expr {
    Test(Box<ExprTest>),
    /// Looks like a comparison, but a column name is unknown.
    Bad,
}

pub struct ExprTest {
    a: Operand,
    b: Operand,
    not: bool,
}

impl ExprTest {
    /// A missing or empty word never equals anything.
    pub fn test(&self, row: &[String]) -> bool {
        let x = self.a.value(row);
        (x.is_some() && x == self.b.value(row)) != self.not
    }
}

static EXPR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(.+?)\s*(!=|=)\s*(.+?)\s*$").unwrap());
static OPERAND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.+?)\s*(?:\[\s*(-?\d+)\s*\])?$").unwrap());

impl Expr {
    /// None for ordinary text, which is then a normal search.
    pub fn parse(text: &str, header: &[String]) -> Option<Self> {
        let found = EXPR.captures(text)?;
        let operand = |s: &str| {
            let parts = OPERAND.captures(s)?;
            let name = fold(parts[1].trim());
            let word: Option<i64> = parts.get(2).and_then(|n| n.as_str().parse().ok());
            Some((header.iter().position(|h| fold(h.trim()) == name), word))
        };
        let (a, a_word) = operand(&found[1])?;
        let (b, b_word) = operand(&found[3])?;
        let (Some(a), Some(b)) = (a, b) else {
            return (a_word.is_some() || b_word.is_some()).then_some(Expr::Bad);
        };
        Some(Expr::Test(Box::new(ExprTest {
            a: Operand { column: a, word: a_word },
            b: Operand { column: b, word: b_word },
            not: &found[2] == "!=",
        })))
    }
}
