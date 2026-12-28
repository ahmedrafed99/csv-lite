use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Lower-case and drop accents, so "creme" finds "Crème".
pub fn fold(s: &str) -> String {
    if s.is_ascii() {
        s.to_ascii_lowercase()
    } else {
        s.nfd().filter(|&c| !is_combining_mark(c)).collect::<String>().to_lowercase()
    }
}
