//! CSV and TSV: encoding, delimiter and parsing.

use std::borrow::Cow;

const DELIMITERS: [u8; 4] = [b',', b';', b'\t', b'|'];

/// UTF-8, or Windows-1252 when it is not valid UTF-8 (Excel exports).
pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => encoding_rs::WINDOWS_1252.decode_without_bom_handling(bytes).0,
    }
}

/// The delimiter found most often in the first line, outside quotes.
fn delimiter(text: &str) -> u8 {
    let mut counts = [0usize; DELIMITERS.len()];
    let mut quoted = false;
    for byte in text.bytes() {
        if byte == b'"' {
            quoted = !quoted;
        } else if !quoted && byte == b'\n' {
            break;
        } else if !quoted {
            if let Some(i) = DELIMITERS.iter().position(|&d| d == byte) {
                counts[i] += 1;
            }
        }
    }
    // The first of the highest wins, so a single-column file reads as comma separated.
    let best = (1..counts.len()).fold(0, |a, b| if counts[b] > counts[a] { b } else { a });
    DELIMITERS[best]
}

/// Rows may differ in length; blank lines are skipped.
pub fn parse(text: &str, tsv: bool) -> Result<Vec<Vec<String>>, String> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(if tsv { b'\t' } else { delimiter(text) })
        .from_reader(text.as_bytes());
    let mut rows = Vec::new();
    for record in reader.records() {
        let row: Vec<String> = record.map_err(|e| e.to_string())?.iter().map(String::from).collect();
        if row.len() > 1 || !row[0].is_empty() {
            rows.push(row);
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_delimiter_and_keeps_quoted_fields() {
        let rows = parse("a;b;c\n\"x;y\";\"say \"\"hi\"\"\";\"two\nlines\"\n\n1;2\n", false).unwrap();
        assert_eq!(rows, [vec!["a", "b", "c"], vec!["x;y", "say \"hi\"", "two\nlines"], vec!["1", "2"]]);
    }

    #[test]
    fn reads_windows_1252_and_drops_the_bom() {
        assert_eq!(decode(b"cr\xE8me"), "crème");
        assert_eq!(decode(b"\xEF\xBB\xBFname"), "name");
    }
}
