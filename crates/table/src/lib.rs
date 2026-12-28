//! Reads any supported file into rows of text. The first row is the header.
//! Works on bytes, so it runs natively and in WebAssembly.

mod excel;
mod text;

use std::path::Path;

pub const TEXT_EXTENSIONS: [&str; 2] = ["csv", "tsv"];
pub const EXCEL_EXTENSIONS: [&str; 4] = ["xlsx", "xlsm", "xls", "ods"];

pub struct Table {
    /// Sheet names of a workbook; empty for CSV and TSV.
    pub sheets: Vec<String>,
    /// The sheet that was read.
    pub sheet: usize,
    pub rows: Vec<Vec<String>>,
}

fn extension(name: &str) -> String {
    Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn is_excel(name: &str) -> bool {
    EXCEL_EXTENSIONS.contains(&extension(name).as_str())
}

/// `name` is the file's name: its extension says what the bytes are.
pub fn read(name: &str, bytes: &[u8], sheet: usize) -> Result<Table, String> {
    if is_excel(name) {
        return excel::read(bytes, sheet);
    }
    let rows = text::parse(&text::decode(bytes), extension(name) == "tsv")?;
    Ok(Table { sheets: Vec::new(), sheet: 0, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installer_registers_every_type() {
        let config = include_str!("../../../src-tauri/tauri.conf.json");
        let hooks = include_str!("../../../src-tauri/installer-hooks.nsh");
        for extension in TEXT_EXTENSIONS.iter().chain(&EXCEL_EXTENSIONS) {
            assert!(config.contains(&format!("\"{extension}\"")), "tauri.conf.json: {extension}");
            assert!(hooks.contains(&format!("\".{extension}\"")), "installer-hooks.nsh: {extension}");
        }
    }
}
