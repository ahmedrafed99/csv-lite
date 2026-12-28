//! Excel and OpenDocument workbooks: one sheet at a time, every cell as text.

use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};

use super::Table;

/// Excel keeps 15 significant digits; this hides the rest (0.1+0.2 shows as 0.3).
fn number(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return value.to_string();
    }
    let rounded: f64 = format!("{value:.14e}").parse().unwrap_or(value);
    rounded.to_string()
}

fn cell(data: &Data) -> String {
    match data {
        Data::Empty => String::new(),
        Data::Float(value) => number(*value),
        Data::Bool(value) => if *value { "TRUE" } else { "FALSE" }.into(),
        Data::DateTime(value) if value.is_duration() => match value.as_duration() {
            Some(d) => format!("{}:{:02}:{:02}", d.num_hours(), d.num_minutes() % 60, d.num_seconds() % 60),
            None => number(value.as_f64()),
        },
        Data::DateTime(value) => match value.as_datetime() {
            // Below 1 there is no date, only a time of day.
            Some(t) if value.as_f64() < 1.0 => t.format("%H:%M:%S").to_string(),
            Some(t) if value.as_f64().fract() == 0.0 => t.format("%Y-%m-%d").to_string(),
            Some(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
            None => number(value.as_f64()),
        },
        other => other.to_string(),
    }
}

pub fn read(bytes: &[u8], sheet: usize) -> Result<Table, String> {
    let mut workbook = open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let sheets = workbook.sheet_names();
    let sheet = sheet.min(sheets.len().saturating_sub(1));
    let name = sheets.get(sheet).ok_or("The workbook has no sheets")?;
    let range = workbook.worksheet_range(name).map_err(|e| e.to_string())?;
    let rows = range.rows().map(|row| row.iter().map(cell).collect()).collect();
    Ok(Table { sheets, sheet, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_as_in_excel() {
        assert_eq!(number(3.0), "3");
        assert_eq!(number(0.1 + 0.2), "0.3");
        assert_eq!(number(-12.5), "-12.5");
    }
}
