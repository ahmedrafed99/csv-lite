//! Search, filters, sorting and highlighting of a table. No browser code, so it can be tested.

mod choices;
mod expr;
mod filter;
mod highlight;
mod query;
mod terms;
mod text;

pub use choices::{count_choices, find_choices, pick_list, ticked, toggle, Choice};
pub use expr::Expr;
pub use filter::{Filter, Mark};
pub use highlight::{segments, Segment};
pub use query::{run, Compare, Marks, Outcome, Table};
pub use text::fold;

#[cfg(test)]
mod tests;
