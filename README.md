# CSV Lite

Read-only table view for `.csv` and `.tsv` files. No dependencies, no build step.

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

## Build and install

    git clone https://github.com/ahmedrafed99/csv-lite.git
    cd csv-lite
    npx @vscode/vsce package
    code --install-extension csv-lite-0.13.0.vsix

Uninstall: `code --uninstall-extension local.csv-lite`
