# CSV Lite

Read-only table view for `.csv` and `.tsv` files, as a VS Code extension and as a Windows desktop
app that also opens Excel and OpenDocument files (`.xlsx`, `.xlsm`, `.xls`, `.ods`). Both run the
same interface, written in Rust and compiled to WebAssembly.

![CSV Lite filtering a product list, with matches highlighted](https://github.com/ahmedrafed99/csv-lite/raw/HEAD/docs/screenshot.png)

- Detects `,` `;` tab and `|` delimiters; reads UTF-8 and Windows-1252
- Search and filters match all the words you type, in any order; `"quotes"` keep a phrase
  together; `30ml` also finds `30 ml`; a single letter such as `s` only matches on its own,
  not inside a word
- "Match all words" tickbox: untick it to also see rows with only some of your words,
  ranked so the ones containing the most words come first
- Filter each column: `text` contains, `=text` exact, `!text` excludes, `!=text` not exactly,
  `=@column` / `!=@column` same as or differs from another column, `>10` `<=5` numbers,
  `>1 <10` range, `=` empty, `!=` not empty. Accents and case are ignored; matches are highlighted
- Typing `@` in a column filter suggests column names (arrows, then Enter, Tab or click)
- Search all columns (Ctrl+F), click a header to sort, drag its edge to resize
- Long cells are clipped; right-click the top left corner and pick "Don't clip cells" to have
  columns fit the text on screen instead
- Right-click a header to hide its column. Hover a header for a checkbox: tick some, then pick
  "Select all left" or "right" and Hide. "N hidden" in the toolbar brings them back
- Drag a header to move its column (Esc cancels); "Reset columns" restores the file order.
  The order is remembered for all files with the same header row
- Click a cell to see the full value, Ctrl+C to copy it; double-click selects the whole cell
- Right-click a cell or row number for Copy cell / Copy row (plus Copy selection when text is selected)
- Hover for copy buttons: on a cell (its value) and beside the row number (the whole row,
  tab-separated, ready to paste into a spreadsheet)
- "Open in browser" shows the same table in your browser, for more room, keeping your search,
  filters and sort. One page holds a tab per CSV and updates when a file changes. It is served
  by VS Code on `127.0.0.1` behind a secret address, so it works while VS Code is open
- "Open as text" switches to the normal editor

## Desktop app

- Open a file by double-clicking it, with `+` or Ctrl+O, or by dropping it on the window
- Ctrl+W closes a tab, Ctrl+Tab goes to the next; a tab reloads when its file changes on disk
- Excel files show values only (no colours, merged cells or charts), one sheet at a time

## Build and install

Needs Rust, Node, the Microsoft C++ build tools (for the app) and:

    rustup target add wasm32-unknown-unknown
    cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock> --locked

VS Code extension:

    sh tools/build.sh extension
    code --install-extension csv-lite-<version>.vsix

Desktop app: `sh tools/build.sh`, then run the installer it names. To make it the default: Windows
Settings, "Default apps", "CSV Lite".

Uninstall the extension: `code --uninstall-extension local.csv-lite`

## Layout

- `crates/engine` search, filters, sorting and highlighting; no browser code, tested with `cargo test`
- `crates/table` reads CSV, TSV and Excel files
- `crates/ui` the interface: `shell.rs` is the tab bar, `viewer/` the table, `viewer/host.rs` the
  difference between VS Code, the browser page and the app
- `crates/api` what the interface and its hosts send each other
- `extension.js`, `browser.js`, `pages.js` the VS Code side
- `src-tauri` the desktop app

`node tools/extension-harness.js file.csv` runs the extension in any browser, without VS Code.
