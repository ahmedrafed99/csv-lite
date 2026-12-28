const vscode = acquireVsCodeApi();
const $ = id => document.getElementById(id);
const scroller = $('scroller'), head = $('head'), body = $('body');
// table scrolls sideways and holds header, filters and rows in one layer;
// scroller (inside it) scrolls the rows up and down.
const table = $('table'), wide = $('wide'), vbar = $('vbar'), thumb = $('thumb');
const search = $('search'), info = $('info'), cellBar = $('cell');
const filterRow = $('filters'), clearButton = $('clear'), allBox = $('all'), spacesBox = $('spaces');
const resetButton = $('reset');

const ROW = 24;            // row height in px, must match viewer.css
const MAX_HEIGHT = 15e6;   // browsers cap element height; scale scrolling past this

const state = Object.assign({ q: '', all: true, spaces: false, f: {}, order: [], hidden: [], col: -1, dir: 1, top: 0, left: 0 }, vscode.getState());
let header = [], rows = [], view = [], widths = [], numWidth = 50;
let selected = null;
let dcol = -1, dcount = null; // distinct(): the column, and how many rows each shown row stands for
let marks = { all: [], cols: {} }; // what to highlight
const chosen = new Set(); // columns ticked in the header
// The columns on screen, in display order.
const shown = () => state.order.filter(c => !state.hidden.includes(c));

// Lower-case and drop accents, so "creme" finds "Crème".
const fold = s => /^[\x00-\x7f]*$/.test(s) ? s.toLowerCase()
  : s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

// Split a query into one pattern per word; all must be found, in any order.
// "quoted words" stay together. A size such as 30ml also finds "30 ml", but not "130ml".
function toTerms(query) {
  const text = fold(query).replace(/(\d)\s+(ml|cl|mg|mcg|kg|gr|g|l)(?![a-z0-9])/g, '$1$2');
  const escape = s => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  // "Spaces count": a space before the whole query starts a word, one after it ends a word.
  const lead = state.spaces && /^\s/.test(query), trail = state.spaces && /\s$/.test(query);
  return [...text.matchAll(/"([^"]*)"?|[^\s"]+/g)]
    .map((m, i, all) => {
      const size = m[1] === undefined && m[0].match(/^(\d+(?:[.,]\d+)?)(ml|cl|mg|mcg|kg|gr|g|l)$/);
      if (size) {
        const number = size[1].replace(/[.,]/, '[.,]');
        return new RegExp(`(?<![\\d.,])${number} *${size[2]}(?![a-z])`, 'g');
      }
      const raw = m[1] === undefined ? m[0] : m[1];
      const word = raw.trim();
      if (!word) return null;
      // A space inside quotes is a word edge (also at the start or end of a cell): " pf" starts
      // a word, "pf " ends one, " pf " is the word on its own. A single letter is always on its own.
      const alone = /^\p{L}$/u.test(word);
      const before = alone || /^\s/.test(raw) || (lead && i === 0) ? '(?<![\\p{L}\\p{N}])' : '';
      const after = alone || /\s$/.test(raw) || (trail && i === all.length - 1) ? '(?![\\p{L}\\p{N}])' : '';
      return new RegExp(before + escape(word) + after, 'gu');
    })
    .filter(Boolean);
}

const hasAll = (folded, terms) => terms.every(t => folded.search(t) !== -1);
const hits = (folded, terms) => terms.reduce((n, t) => n + (folded.search(t) !== -1), 0);

// Parse a column filter into a cell test and what to highlight in matching cells.
function parseFilter(text) {
  // "distinct()" shows one row per value of this column; "distinct(cr)" first narrows to cells matching "cr".
  const dis = text.match(/^distinct\(\s*(.*?)\s*\)?$/i);
  if (dis && /\)\s*$/.test(text)) {
    const inner = dis[1] ? parseFilter(dis[1]) : null;
    return { test: inner ? inner.test : () => true, mark: inner && inner.mark, terms: inner && inner.terms, distinct: true };
  }
  // One or more number conditions, all required: ">5", or a range such as ">1 <10".
  if (/^(?:(?:>=|<=|>|<)\s*-?\d+(?:[.,]\d+)?\s*)+$/.test(text)) {
    const tests = [...text.matchAll(/(>=|<=|>|<)\s*(-?\d+(?:[.,]\d+)?)/g)].map(([, op, number]) => {
      const n = Number(number.replace(',', '.'));
      return { '>': v => v > n, '<': v => v < n, '>=': v => v >= n, '<=': v => v <= n }[op];
    });
    return { test: v => v !== '' && !isNaN(v) && tests.every(t => t(Number(v))), mark: { whole: true } };
  }
  if (text === '!=') return { test: v => v !== '' };
  // "=@column" compares with that column in the same row; "!=@column" is the opposite.
  const compare = text.match(/^(!?)=\s*@(.+?)\s*$/);
  const other = compare ? header.findIndex(name => fold(name.trim()) === fold(compare[2])) : -1;
  if (other >= 0) {
    const not = compare[1] === '!';
    return {
      test: (v, row) => (fold(v) === fold(row[other] || '')) !== not,
      mark: not ? undefined : { whole: true },
      ref: true, // names an existing column: shown like a link
    };
  }
  if (text.startsWith('!=')) {
    const q = fold(text.slice(2));
    return { test: v => fold(v) !== q };
  }
  // "=a|b" matches cells equal to any of the values (an empty one means empty cells).
  if (text[0] === '=' && text.includes('|')) {
    const set = new Set(text.slice(1).split('|').map(v => fold(v.trim())));
    return { test: v => set.has(fold(v.trim())), mark: { whole: true } };
  }
  if (text[0] === '=') {
    const q = fold(text.slice(1));
    return { test: v => fold(v) === q, mark: { whole: true } };
  }
  if (text[0] === '!') {
    const q = fold(text.slice(1));
    return { test: v => !q || !fold(v).includes(q) };
  }
  const terms = toTerms(text);
  return { test: v => hasAll(fold(v), terms), mark: { terms }, terms };
}

// Row test typed in the search box: "name[1] = matched_name[1]" (or "!="). [n] is the nth word
// (1-based, negative counts from the end); without it the whole cell is compared.
// Returns { test } when it is one, { bad: true } when it looks like one but a column is unknown,
// and null for ordinary text (which is then a normal search).
function parseExpr(text) {
  const m = text.match(/^\s*(.+?)\s*(!=|=)\s*(.+?)\s*$/);
  if (!m) return null;
  const operand = s => {
    const p = s.match(/^(.+?)\s*(?:\[\s*(-?\d+)\s*\])?$/);
    const col = header.findIndex(name => fold(name.trim()) === fold(p[1].trim()));
    return { col, idx: p[2] === undefined ? 0 : Number(p[2]), has: p[2] !== undefined };
  };
  const a = operand(m[1]), b = operand(m[3]);
  if (a.col < 0 || b.col < 0) return a.has || b.has ? { bad: true } : null;
  const get = (row, o) => {
    const v = row[o.col] || '';
    if (!o.has) return fold(v.trim());
    const words = v.trim().split(/\s+/).filter(Boolean);
    return o.idx === 0 ? undefined : fold(words[o.idx > 0 ? o.idx - 1 : words.length + o.idx] ?? '') || undefined;
  };
  const not = m[2] === '!=';
  return { test: row => {
    const x = get(row, a), y = get(row, b);
    return (x !== undefined && x !== '' && x === y) !== not;
  } };
}

// [start, end] positions in the original string where any of the terms occurs.
function find(value, terms) {
  let folded = '';
  const at = []; // folded position -> original position
  for (let i = 0; i < value.length;) {
    const ch = String.fromCodePoint(value.codePointAt(i));
    const f = fold(ch);
    for (let k = 0; k < f.length; k++) at.push(i);
    folded += f;
    i += ch.length;
  }
  at.push(value.length);
  const found = [];
  for (const term of terms) {
    for (const { index, 0: hit } of folded.matchAll(term)) {
      const end = index + hit.length;
      found.push([at[index], Math.max(at[end], at[end - 1] + 1)]);
    }
  }
  return found;
}

// Fill an element with a cell value, wrapping matches in <mark>.
// "fit" is how many characters are visible; a match past that is scrolled into view.
function paint(el, value, c, fit) {
  const own = marks.cols[c];
  let found = [];
  if (value) {
    if (own && own.whole) found.push([0, value.length]);
    const terms = [...(own && own.terms || []), ...marks.all];
    if (terms.length) found.push(...find(value, terms));
  }
  if (!found.length) { el.textContent = value; return; }
  found.sort((a, b) => a[0] - b[0]);
  let pos = 0;
  if (fit && found[0][1] > fit) {
    pos = Math.max(0, found[0][0] - 6);
    el.textContent = '…';
  } else {
    el.textContent = '';
  }
  for (const [start, end] of found) {
    if (end <= pos) continue;
    const from = Math.max(start, pos);
    const mark = document.createElement('mark');
    mark.textContent = value.slice(from, end);
    el.append(value.slice(pos, from), mark);
    pos = end;
  }
  el.append(value.slice(pos));
}

function showCell() {
  if (!selected) { cellBar.textContent = ''; return; }
  const { r, c } = selected;
  const value = document.createElement('span');
  paint(value, rows[r][c] || '', c);
  cellBar.replaceChildren(header[c] + ': ', value);
}

function detectDelimiter(text) {
  const counts = { ',': 0, ';': 0, '\t': 0, '|': 0 };
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === '"') quoted = !quoted;
    else if (!quoted && c === '\n') break;
    else if (!quoted && c in counts) counts[c]++;
  }
  return Object.keys(counts).reduce((a, b) => counts[b] > counts[a] ? b : a);
}

// RFC 4180: quoted fields may contain delimiters, newlines and "" escapes.
function parse(text, delim) {
  const out = [];
  let row = [], i = 0;
  const n = text.length;
  while (i < n) {
    let field = '';
    if (text[i] === '"') {
      i++;
      while (i < n) {
        const q = text.indexOf('"', i);
        if (q === -1) { field += text.slice(i); i = n; break; }
        field += text.slice(i, q);
        i = q + 1;
        if (text[i] !== '"') break;
        field += '"';
        i++;
      }
    }
    const start = i;
    while (i < n && text[i] !== delim && text[i] !== '\n' && text[i] !== '\r') i++;
    field += text.slice(start, i);
    row.push(field);
    if (text[i] === delim) {
      i++;
      if (i === n) row.push('');
      else continue;
    } else {
      if (text[i] === '\r') i++;
      if (text[i] === '\n') i++;
    }
    if (row.length > 1 || row[0] !== '') out.push(row);
    row = [];
  }
  if (row.length) out.push(row);
  return out;
}

function decode(bytes) {
  try { return new TextDecoder('utf-8', { fatal: true }).decode(bytes); }
  catch { return new TextDecoder('windows-1252').decode(bytes); } // Excel exports
}

function load(bytes, tsv, orders = {}, hidden = {}, fit = false) {
  const text = decode(bytes);
  const all = parse(text, tsv ? '\t' : detectDelimiter(text));
  header = all.shift() || [];
  rows = all;
  let cols = header.length;
  for (const r of rows) if (r.length > cols) cols = r.length;
  while (header.length < cols) header.push('');
  if (state.col >= cols) state.col = -1;
  for (const c of Object.keys(state.f)) if (c >= cols) delete state.f[c];
  // Display order of the columns; everything else uses the file's column numbers.
  // The saved order applies to every file with this header row.
  const saved = orders[JSON.stringify(header)];
  state.order = saved && saved.length === cols ? saved : [...header.keys()];
  state.hidden = (hidden[JSON.stringify(header)] || []).filter(c => c < cols);
  chosen.clear();
  filterRow.replaceChildren(); // rebuilt by renderHead

  manual.clear();
  fitCells = fit;
  widths = header.map((h, c) => sampleWidth(c));
  numWidth = numFit(rows.length);
  findChoices();
  selected = null;
  showCell();
  search.value = state.q;
  allBox.checked = state.all;
  spacesBox.checked = state.spaces;
  const { top, left } = state;
  update();
  render(); // gives the body its height, otherwise the scroll position is clamped to 0
  scroller.scrollTop = top;
  table.scrollLeft = left;
  render();
}

// Rebuild the list of visible row indexes (search, column filters, then sort).
function update() {
  const expr = parseExpr(state.q);
  search.classList.toggle('expr', !!(expr && expr.test));
  search.classList.toggle('bad', !!(expr && expr.bad));
  const terms = expr && expr.test ? [] : toTerms(state.q);
  const filters = Object.entries(state.f).filter(([, text]) => text)
    .map(([c, text]) => ({ c: +c, ...parseFilter(text) }));
  marks = { all: terms, cols: {} };
  for (const f of filters) marks.cols[f.c] = f.mark;
  // Unticked "Match all words": a row needs only one of the words, and scores one point
  // for each word it contains (in the search and in word filters).
  const loose = !state.all;
  const scores = new Uint16Array(rows.length);
  const unseen = new Set(state.hidden);
  const whole = row => fold((unseen.size ? row.filter((_, c) => !unseen.has(c)) : row).join('\n'));
  view = [];
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    let score = 0, keep = true;
    if (expr && expr.test && !expr.test(row)) continue;
    for (const f of filters) {
      const v = row[f.c] || '';
      if (loose && f.terms && f.terms.length) {
        const n = hits(fold(v), f.terms);
        if (!n) { keep = false; break; }
        score += n;
      } else if (!f.test(v, row)) {
        keep = false;
        break;
      }
    }
    if (keep && terms.length) {
      const text = whole(row);
      if (loose) {
        const n = hits(text, terms);
        if (n) score += n; else keep = false;
      } else if (!hasAll(text, terms)) {
        keep = false;
      }
    }
    if (keep) { view.push(i); scores[i] = score; }
  }
  const { col, dir } = state;
  // Best matches first, unless a column is being sorted.
  const ranked = loose && col < 0 && (terms.length > 1 || filters.some(f => f.terms && f.terms.length > 1));
  if (ranked) {
    // Rows with equally many words: the one with the rarer words comes first,
    // so "doliprane" outranks "500mg" when only one of them is found.
    const sources = [];
    if (terms.length) sources.push({ terms, text: whole });
    for (const f of filters) {
      if (f.terms && f.terms.length) sources.push({ terms: f.terms, text: row => fold(row[f.c] || '') });
    }
    const list = sources.flatMap((s, source) => s.terms.map(re => ({ re, source })));
    const found = new Uint8Array(view.length * list.length), df = new Uint32Array(list.length);
    view.forEach((i, k) => {
      const texts = sources.map(s => s.text(rows[i]));
      list.forEach((t, j) => {
        if (texts[t.source].search(t.re) !== -1) { found[k * list.length + j] = 1; df[j]++; }
      });
    });
    const rarity = new Float32Array(rows.length);
    view.forEach((i, k) => {
      list.forEach((t, j) => { if (found[k * list.length + j]) rarity[i] += Math.log(1 + view.length / df[j]); });
    });
    view.sort((a, b) => scores[b] - scores[a] || rarity[b] - rarity[a] || a - b);
  }
  // distinct(): keep the first row of each value; the most common values come first.
  dcol = -1; dcount = null;
  const dis = filters.find(f => f.distinct);
  if (dis) {
    const seen = new Map(), kept = [];
    for (const i of view) {
      const key = fold((rows[i][dis.c] || '').trim());
      const entry = seen.get(key);
      if (entry) entry.n++; else { const e = { n: 1 }; seen.set(key, e); kept.push([i, e]); }
    }
    dcol = dis.c;
    dcount = new Map(kept.map(([i, e]) => [i, e.n]));
    view = kept.map(([i]) => i);
    if (col < 0 && !ranked) view.sort((a, b) => dcount.get(b) - dcount.get(a) || a - b);
  }
  if (col >= 0) {
    const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' });
    view.sort((a, b) => {
      const x = rows[a][col] || '', y = rows[b][col] || '';
      if (!x || !y) return x ? -1 : y ? 1 : 0; // empty cells always last
      const nx = Number(x), ny = Number(y);
      const diff = isNaN(nx) || isNaN(ny) ? collator.compare(x, y) : nx - ny;
      return diff * dir;
    });
  }
  const filtered = terms.length > 0 || filters.length > 0 || !!(expr && expr.test);
  clearButton.hidden = !filtered;
  info.textContent = (filtered ? `${view.length.toLocaleString()} of ` : '') +
    `${rows.length.toLocaleString()} rows · ${header.length} columns` +
    (dis ? ` · distinct ${header[dis.c].trim()}` : '') +
    (ranked ? ' · best matches first' : '');
  renderHead();
  showCell();
}

function span(cls, text, width) {
  const el = document.createElement('span');
  el.className = cls;
  el.textContent = text;
  el.style.width = width + 'px';
  return el;
}

function renderHead() {
  head.replaceChildren(span('num', '#', numWidth));
  shown().forEach(c => {
    const name = header[c];
    const el = span('th', name + (state.col === c ? (state.dir > 0 ? ' ▲' : ' ▼') : ''), widths[c]);
    el.title = name;
    el.dataset.c = c;
    const grip = document.createElement('i');
    grip.dataset.grip = c;
    const tick = document.createElement('input');
    tick.type = 'checkbox';
    tick.className = 'tick';
    tick.title = 'Select column';
    tick.dataset.pick = c;
    tick.checked = chosen.has(c);
    el.classList.toggle('chosen', tick.checked);
    el.append(tick, grip);
    head.append(el);
  });
  const total = shown().reduce((sum, c) => sum + widths[c], numWidth);
  head.style.width = filterRow.style.width = body.style.width = wide.style.width = total + 'px';
  resetButton.hidden = state.order.every((c, i) => c === i);
  renderFilters();
  renderColumnTools();
}

// Inputs are only rebuilt on load and reorder, so typing keeps its focus.
function renderFilters() {
  const columns = shown();
  if (filterRow.children.length !== columns.length + 1) {
    filterRow.replaceChildren(span('num', '', numWidth));
    columns.forEach(c => {
      const input = document.createElement('input');
      input.dataset.f = c;
      input.placeholder = 'filter';
      filterRow.append(input);
    });
  }
  filterRow.children[0].style.width = numWidth + 'px';
  columns.forEach((c, i) => {
    const input = filterRow.children[i + 1];
    input.style.width = widths[c] + 'px';
    input.classList.toggle('pick', !!(choices[c]));
    if (input !== document.activeElement) input.value = state.f[c] || '';
    input.classList.toggle('on', !!state.f[c]);
    input.classList.toggle('ref', !!parseFilter(state.f[c] || '').ref);
  });
}

// Columns are sized from a sample of rows and longer text is clipped. With "Don't clip cells"
// they instead fit the text currently on screen; scrolling to longer text widens them.
// A column the user resized by hand keeps its width.
const MAX_CLIPPED = 360, MAX_COL = 1200, SAMPLE = 200;
let fitCells = false;
const manual = new Set();
const measurer = document.createElement('canvas').getContext('2d');
function fitWidth(c, cells, max = MAX_COL) {
  measurer.font = getComputedStyle(document.body).font;
  let px = measurer.measureText(header[c] + ' ▼').width + 24; // header + sort arrow + resize handle
  // Character count is a cheap proxy for pixel width: only measure the longest few.
  const longest = cells.slice().sort((x, y) => y.length - x.length).slice(0, 3);
  for (const v of longest) px = Math.max(px, measurer.measureText(v).width + 16);
  return Math.min(max, Math.max(60, Math.ceil(px)));
}

const sampleWidth = c => fitWidth(c, rows.slice(0, SAMPLE).map(r => r[c] || ''), MAX_CLIPPED);

function setFitCells(on) {
  fitCells = on;
  vscode.postMessage({ type: 'fit', on });
  widths = widths.map((w, c) => manual.has(c) ? w : sampleWidth(c));
  renderHead();
  render(); // widens to the rows on screen when fitting
  save();
}

// The # column fits the largest row number on screen (digits plus room for the copy button).
function numFit(n) { return Math.max(48, String(n).length * 8 + 36); }

function render() {
  const height = Math.min(view.length * ROW, MAX_HEIGHT);
  body.style.height = height + 'px';
  const count = Math.ceil(scroller.clientHeight / ROW) + 10;
  const top = drawnTop = scroller.scrollTop;
  let first, offset;
  if (view.length * ROW <= MAX_HEIGHT) {
    first = Math.max(0, Math.floor(top / ROW) - 5);
    offset = first * ROW;
  } else {
    const ratio = top / Math.max(1, height + ROW - scroller.clientHeight);
    first = Math.max(0, Math.floor(ratio * (view.length - count + 10)));
    offset = Math.min(top, height - count * ROW);
  }
  const last = Math.min(view.length, first + count);
  let refit = false;
  for (const c of fitCells ? shown() : []) {
    if (manual.has(c)) continue;
    const cells = [];
    for (let k = first; k < last; k++) cells.push(rows[view[k]][c] || '');
    const w = fitWidth(c, cells);
    if (w !== widths[c]) { widths[c] = w; refit = true; }
  }
  let biggest = 0;
  for (let k = first; k < last; k++) biggest = Math.max(biggest, view[k] + 1);
  const nw = numFit(biggest);
  if (nw !== numWidth) { numWidth = nw; refit = true; }
  if (refit) renderHead();
  const frag = document.createDocumentFragment();
  for (let k = first; k < last; k++) {
    const i = view[k];
    const el = document.createElement('div');
    el.className = k % 2 ? 'row odd' : 'row';
    el.style.top = offset + (k - first) * ROW + 'px';
    el.append(span('num', i + 1, numWidth));
    for (const c of shown()) {
      const td = span('td', '', widths[c]);
      paint(td, rows[i][c] || '', c, Math.floor((widths[c] - 16) / 9)); // 9px: capitals are wide
      if (c === dcol && dcount) {
        td.classList.add('counted');
        const n = document.createElement('span');
        n.className = 'cnt';
        n.textContent = dcount.get(i).toLocaleString();
        td.append(n);
      }
      td.dataset.r = i;
      td.dataset.c = c;
      if (selected && selected.r === i && selected.c === c) td.classList.add('sel');
      el.append(td);
    }
    frag.append(el);
  }
  body.replaceChildren(frag);
  layoutBar();
}

function save() {
  state.top = scroller.scrollTop;
  state.left = table.scrollLeft;
  vscode.setState(state);
}

let frame = 0, drawnTop = -1;
function onScroll() {
  if (move && move.active && !move.done) aim();
  if (frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    if (scroller.scrollTop !== drawnTop) render();
    layoutBar();
    save();
  });
}
scroller.addEventListener('scroll', onScroll);
table.addEventListener('scroll', onScroll);

// Vertical scrollbar. The native one would sit at the far right of the wide table, so the
// rows' own scrollbar is hidden and this one stays at the window's edge.
function layoutBar() {
  const visible = scroller.clientHeight, total = scroller.scrollHeight;
  vbar.hidden = total <= visible;
  if (vbar.hidden) return;
  vbar.style.top = scroller.offsetTop + 'px';
  vbar.style.height = visible + 'px';
  const size = Math.max(28, visible * visible / total);
  thumb.style.height = size + 'px';
  thumb.style.top = scroller.scrollTop / (total - visible) * (visible - size) + 'px';
}

let barDrag = null;
thumb.addEventListener('pointerdown', e => {
  thumb.setPointerCapture(e.pointerId);
  thumb.classList.add('active');
  barDrag = { y: e.clientY, top: scroller.scrollTop };
  e.preventDefault();
});
thumb.addEventListener('pointermove', e => {
  if (!barDrag) return;
  const free = vbar.clientHeight - thumb.offsetHeight;
  scroller.scrollTop = barDrag.top + (e.clientY - barDrag.y) * (scroller.scrollHeight - scroller.clientHeight) / free;
});
thumb.addEventListener('pointerup', () => { barDrag = null; thumb.classList.remove('active'); });
vbar.addEventListener('pointerdown', e => {
  if (e.target !== vbar) return;
  const above = e.clientY < thumb.getBoundingClientRect().top;
  scroller.scrollTop += (above ? -0.9 : 0.9) * scroller.clientHeight;
});
window.addEventListener('resize', render);
window.addEventListener('pagehide', save);

function apply() {
  update();
  scroller.scrollTop = 0;
  render();
  save();
}

let timer;
function applySoon() {
  clearTimeout(timer);
  timer = setTimeout(apply, 200);
}

// Filter help. Our own tooltip, because the delay of a "title" one cannot be set.
const TIP_DELAY = 1000;
const tip = document.createElement('div');
tip.id = 'tip';
tip.hidden = true;
tip.textContent = [
  'TEXT',
  'creme 50ml  →  has both, any order',
  '"eau de"  →  exact phrase',
  '!bio  →  does not contain bio',
  '',
  'EXACT',
  '=1  →  only 1',
  '!=1  →  all but 1',
  '',
  'COLUMNS',
  '=@name  →  same as column "name"',
  '!=@name  →  differs from it',
  '',
  'NUMBERS',
  '>5   <=5  →  compare',
  '>1 <10  →  between',
  '',
  'EMPTY',
  '=  →  empty',
  '!=  →  not empty',
  '',
  'Esc clears',
].join('\n');
document.body.append(tip);

let tipTimer;
function hideTip() {
  clearTimeout(tipTimer);
  tip.hidden = true;
}
filterRow.addEventListener('mouseover', e => {
  const input = e.target.closest('input');
  if (!input) return;
  hideTip();
  tipTimer = setTimeout(() => {
    if (suggestFor) return; // the column list is open in the same place
    const box = input.getBoundingClientRect();
    tip.hidden = false;
    tip.style.left = Math.max(0, Math.min(box.left, innerWidth - tip.offsetWidth - 8)) + 'px';
    tip.style.top = box.bottom + 4 + 'px';
  }, TIP_DELAY);
});
filterRow.addEventListener('mouseout', hideTip);
// Get out of the way as soon as the box is used.
for (const type of ['mousedown', 'keydown']) filterRow.addEventListener(type, hideTip);

// Column names suggested while typing "@" in a filter. Arrows move, Enter/Tab/click picks.
// Registered before the other filter key handlers, so Esc closes the list first.
const suggest = document.createElement('div');
suggest.id = 'suggest';
suggest.hidden = true;
document.body.append(suggest);
let suggestFor = null; // the filter input the list belongs to

const hideSuggest = () => { suggest.hidden = true; suggestFor = null; };

function setActive(item) {
  suggest.querySelector('.active')?.classList.remove('active');
  item.classList.add('active');
  item.scrollIntoView({ block: 'nearest' });
}

function showSuggest(input) {
  const typed = input.value.match(/^!?=?\s*@(.*)$/);
  if (!typed) return hideSuggest();
  const part = fold(typed[1].trim());
  const rank = name => fold(name) === part ? 0 : fold(name).startsWith(part) ? 1 : 2;
  const names = state.order.filter(c => c !== +input.dataset.f)
    .map(c => header[c].trim())
    .filter(name => name && fold(name).includes(part))
    .sort((a, b) => rank(a) - rank(b));
  // Nothing left to suggest once the name is complete.
  if (!names.length || (names.length === 1 && fold(names[0]) === part)) return hideSuggest();
  hideTip();
  suggestFor = input;
  suggest.replaceChildren(...names.map(name => {
    const item = document.createElement('div');
    item.className = 'item';
    item.textContent = name;
    return item;
  }));
  suggest.hidden = false;
  const box = input.getBoundingClientRect();
  suggest.style.left = Math.max(0, Math.min(box.left, innerWidth - suggest.offsetWidth - 8)) + 'px';
  suggest.style.top = box.bottom + 2 + 'px';
  setActive(suggest.firstChild);
}

function useColumn(name) {
  const input = suggestFor;
  const not = input.value.startsWith('!') ? '!' : '';
  input.value = state.f[input.dataset.f] = `${not}=@${name}`;
  hideSuggest();
  clearTimeout(timer);
  apply();
}

filterRow.addEventListener('input', e => showSuggest(e.target));
filterRow.addEventListener('click', e => { if (e.target.tagName === 'INPUT') showSuggest(e.target); });
filterRow.addEventListener('focusout', hideSuggest);
filterRow.addEventListener('keydown', e => {
  if (suggest.hidden) return;
  const active = suggest.querySelector('.active');
  if (e.key === 'ArrowDown') setActive(active.nextSibling || suggest.firstChild);
  else if (e.key === 'ArrowUp') setActive(active.previousSibling || suggest.lastChild);
  else if (e.key === 'Enter' || e.key === 'Tab') useColumn(active.textContent);
  else if (e.key === 'Escape') hideSuggest();
  else return;
  e.preventDefault();
  e.stopImmediatePropagation();
});
// mousedown, not click: the input must keep its focus.
suggest.addEventListener('mousedown', e => {
  e.preventDefault();
  const item = e.target.closest('.item');
  if (item && e.button === 0) useColumn(item.textContent);
});
table.addEventListener('scroll', hideSuggest);
window.addEventListener('resize', hideSuggest);

// Columns with few repeated values (a type, a category) get a list of those values to tick.
// Registered before the Escape handler that clears a filter, so Esc closes the list first.
const MAX_CHOICES = 300;
let choices = []; // per column: [{ key, label }] or null
function findChoices() {
  choices = header.map((_, c) => {
    const seen = new Map();
    for (const row of rows) {
      const v = row[c] || '';
      if (v.includes('|')) return null;
      const key = fold(v.trim());
      if (!seen.has(key)) {
        if (seen.size >= MAX_CHOICES) return null;
        seen.set(key, v.trim());
      }
    }
    return seen.size >= 2 && seen.size * 20 <= rows.length ? [...seen].map(([key, label]) => ({ key, label })) : null;
  });
}

const picklist = document.createElement('div');
picklist.id = 'picklist';
picklist.hidden = true;
document.body.append(picklist);
let pickFor = null, pickCounts = null;
const hidePick = () => { picklist.hidden = true; pickFor = null; };

// Values currently ticked in a filter: "=a|b" (or a plain "=a").
function ticked(text) {
  if (!text || text[0] !== '=' || text[1] === '@') return new Set();
  return new Set(text.slice(1).split('|').map(v => fold(v.trim())));
}

// How many rows have each value, given the search and the filters of the other columns.
function countChoices(c) {
  const others = Object.entries(state.f).filter(([col, text]) => text && +col !== c)
    .map(([col, text]) => ({ c: +col, ...parseFilter(text) }));
  const expr = parseExpr(state.q);
  const terms = expr && expr.test ? [] : toTerms(state.q);
  const unseen = new Set(state.hidden);
  const counts = new Map();
  for (const row of rows) {
    if (expr && expr.test && !expr.test(row)) continue;
    if (!others.every(f => f.test(row[f.c] || '', row))) continue;
    if (terms.length) {
      const text = fold(row.filter((_, i) => !unseen.has(i)).join('\n'));
      if (state.all ? !hasAll(text, terms) : !hits(text, terms)) continue;
    }
    const key = fold((row[c] || '').trim());
    counts.set(key, (counts.get(key) || 0) + 1);
  }
  return counts;
}

function drawPick() {
  const input = pickFor, c = +input.dataset.f;
  const on = ticked(input.value); // the typed text: state.f is updated after this runs
  // Typing after the last "|" narrows the list: "=cr" shows the values containing "cr".
  const text = input.value;
  const part = text[0] === '=' && text[1] !== '@' ? fold(text.slice(1).split('|').pop().trim()) : '';
  const list = choices[c].filter(x => !part || x.key.includes(part)).sort((a, b) => (pickCounts.get(b.key) || 0) - (pickCounts.get(a.key) || 0));
  picklist.replaceChildren(...list.map(({ key, label }) => {
    const item = document.createElement('div');
    item.className = 'item' + (pickCounts.get(key) ? '' : ' none');
    item.dataset.key = key;
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.checked = on.has(key);
    const name = document.createElement('span');
    name.className = 'name';
    name.textContent = label || '(empty)';
    const n = document.createElement('span');
    n.className = 'n';
    n.textContent = (pickCounts.get(key) || 0).toLocaleString();
    item.append(box, name, n);
    return item;
  }));
}

function showPick(input) {
  const c = +input.dataset.f;
  const text = input.value;
  if (!choices[c] || (text && (text[0] !== '=' || text[1] === '@'))) return hidePick();
  hideTip();
  if (pickFor !== input) { pickFor = input; pickCounts = countChoices(c); }
  drawPick();
  picklist.hidden = false;
  const box = input.getBoundingClientRect();
  picklist.style.minWidth = box.width + 'px';
  picklist.style.left = Math.max(0, Math.min(box.left, innerWidth - picklist.offsetWidth - 8)) + 'px';
  picklist.style.top = box.bottom + 2 + 'px';
}

// mousedown, not click: the input must keep its focus.
picklist.addEventListener('mousedown', e => {
  e.preventDefault();
  const item = e.target.closest('.item');
  if (!item || e.button !== 0 || !pickFor) return;
  const input = pickFor, c = +input.dataset.f;
  const on = ticked(input.value);
  if (on.has(item.dataset.key)) on.delete(item.dataset.key); else on.add(item.dataset.key);
  const label = key => (choices[c].find(x => x.key === key) || { label: key }).label;
  // Keep the list's order, so the text reads the same however the values were ticked.
  const keys = choices[c].map(x => x.key).filter(k => on.has(k));
  const text = keys.length ? '=' + keys.map(label).join('|') : '';
  input.value = text;
  if (text) state.f[c] = text; else delete state.f[c];
  clearTimeout(timer);
  apply();
  drawPick();
});
filterRow.addEventListener('click', e => { if (e.target.tagName === 'INPUT') showPick(e.target); });
filterRow.addEventListener('input', e => showPick(e.target));
filterRow.addEventListener('focusout', hidePick);
filterRow.addEventListener('keydown', e => {
  if (picklist.hidden || e.key !== 'Escape') return;
  hidePick();
  e.preventDefault();
  e.stopImmediatePropagation();
});
table.addEventListener('scroll', hidePick);
window.addEventListener('resize', hidePick);

search.addEventListener('input', () => { state.q = search.value; applySoon(); });
allBox.addEventListener('change', () => { state.all = allBox.checked; apply(); });
spacesBox.addEventListener('change', () => { state.spaces = spacesBox.checked; apply(); });
filterRow.addEventListener('input', e => {
  state.f[e.target.dataset.f] = e.target.value;
  applySoon();
});
filterRow.addEventListener('keydown', e => {
  if (e.key !== 'Escape') return;
  e.target.value = '';
  delete state.f[e.target.dataset.f];
  apply();
});
clearButton.addEventListener('click', () => {
  state.f = {};
  state.q = search.value = '';
  for (const input of filterRow.querySelectorAll('input')) input.value = '';
  apply();
});

// Column resize by dragging the header edge.
let drag = null;
head.addEventListener('pointerdown', e => {
  const c = e.target.dataset.grip;
  if (c === undefined) return;
  drag = { c: +c, x: e.clientX, w: widths[c] };
  e.preventDefault();
});
window.addEventListener('pointermove', e => {
  if (!drag) return;
  manual.add(drag.c);
  widths[drag.c] = Math.max(40, drag.w + e.clientX - drag.x);
  renderHead();
  render();
});
window.addEventListener('pointerup', () => setTimeout(() => { drag = null; }));

// Reorder columns by dragging a header onto another position.
let move = null;

// Full-height overlays: the column being dragged, and where it will land.
const columnShade = document.createElement('div'), dropLine = document.createElement('div');
columnShade.id = 'column-shade';
dropLine.id = 'drop-line';
columnShade.hidden = dropLine.hidden = true;
document.body.append(columnShade, dropLine);

function place(el, left, width) {
  const area = scroller.getBoundingClientRect();
  const top = head.getBoundingClientRect().top;
  const bottom = Math.min(area.top + scroller.clientHeight,
    Math.max(body.getBoundingClientRect().bottom, filterRow.getBoundingClientRect().bottom));
  el.style.left = left + 'px';
  el.style.width = width + 'px';
  el.style.top = top + 'px';
  el.style.height = bottom - top + 'px';
  el.hidden = false;
}

function setOrder(order) {
  state.order = order;
  const moved = order.some((c, i) => c !== i);
  vscode.postMessage({ type: 'order', key: JSON.stringify(header), order: moved ? order : null });
  filterRow.replaceChildren(); // rebuilt in the new order
  renderHead();
  render();
  save();
}

// Mark where the dragged column would land.
function aim() {
  const cells = [...head.querySelectorAll('.th')];
  let at = cells.findIndex(th => move.x < th.getBoundingClientRect().right);
  if (at === -1) at = cells.length - 1;
  const box = cells[at].getBoundingClientRect();
  const after = move.x > box.left + box.width / 2;
  move.to = at + (after ? 1 : 0);
  const source = cells.find(th => +th.dataset.c === move.c).getBoundingClientRect();
  place(columnShade, source.left, source.width);
  place(dropLine, (after ? box.right : box.left) - 2, 3);
}

// Scroll sideways while dragging near the left or right edge.
function edgeScroll() {
  if (!move || !move.active) return;
  const box = table.getBoundingClientRect();
  const step = move.x > box.right - 50 ? 14 : move.x < box.left + 50 ? -14 : 0;
  if (step) {
    table.scrollLeft += step;
    aim();
  }
  requestAnimationFrame(edgeScroll);
}

function endMove(drop) {
  if (!move || !move.active) { move = null; return; }
  const { c, to, id } = move;
  if (head.hasPointerCapture(id)) head.releasePointerCapture(id);
  document.body.classList.remove('dragging');
  columnShade.hidden = dropLine.hidden = true;
  const order = [...state.order];
  const visible = shown(), before = visible[to]; // undefined: after the last one
  if (drop && before !== c) {
    order.splice(order.indexOf(c), 1);
    const last = visible.filter(column => column !== c).pop();
    order.splice(before === undefined ? order.indexOf(last) + 1 : order.indexOf(before), 0, c);
  }
  setOrder(order);
  // Cleared a tick later so the click that follows does not sort.
  move.done = true;
  setTimeout(() => { move = null; });
}

head.addEventListener('pointerdown', e => {
  const { c } = e.target.dataset;
  if (e.button !== 0 || c === undefined) return;
  move = { c: +c, start: e.clientX, x: e.clientX, id: e.pointerId, active: false };
});
window.addEventListener('pointermove', e => {
  if (!move || move.done) return;
  move.x = e.clientX;
  if (!move.active) {
    if (Math.abs(move.x - move.start) < 5) return; // still a click
    move.active = true;
    head.setPointerCapture(move.id);
    document.body.classList.add('dragging');
    requestAnimationFrame(edgeScroll);
  }
  aim();
});
window.addEventListener('pointerup', () => { if (move && !move.done) endMove(true); });
window.addEventListener('pointercancel', () => { if (move && !move.done) endMove(false); });
window.addEventListener('keydown', e => {
  if (e.key === 'Escape' && move && move.active && !move.done) endMove(false);
});

resetButton.addEventListener('click', () => setOrder([...header.keys()]));

// Click a header to sort: ascending, descending, file order.
head.addEventListener('click', e => {
  if (drag || (move && move.active) || e.target.dataset.grip !== undefined || e.target.dataset.c === undefined) return;
  const c = +e.target.dataset.c;
  if (state.col !== c) { state.col = c; state.dir = 1; }
  else if (state.dir === 1) state.dir = -1;
  else state.col = -1;
  update();
  render();
  save();
});

// Copy buttons: one moves to the hovered cell, one to the hovered row's number.
function copyButton(id, title) {
  const button = document.createElement('button');
  button.id = id;
  button.className = 'copy';
  button.title = title;
  return button;
}
const copyCell = copyButton('copy-cell', 'Copy cell');
const copyRow = copyButton('copy-row', 'Copy row');

body.addEventListener('mouseover', e => {
  const row = e.target.closest('.row');
  if (!row) return;
  const num = row.querySelector('.num');
  if (copyRow.parentNode !== num) {
    copyRow.classList.remove('done');
    num.append(copyRow);
  }
  const td = e.target.closest('.td');
  if (td && copyCell.parentNode !== td) {
    copyCell.classList.remove('done');
    td.append(copyCell);
  }
});
body.addEventListener('mouseleave', () => { copyCell.remove(); copyRow.remove(); });

// Tab-separated, in the order shown, so it pastes into spreadsheet columns.
const rowText = r => shown()
  .map(c => rows[r][c] || '')
  .map(v => /[\t\r\n]|^"/.test(v) ? `"${v.replace(/"/g, '""')}"` : v)
  .join('\t');

function copy(button, text) {
  vscode.postMessage({ type: 'copy', text });
  button.classList.add('done');
  setTimeout(() => button.classList.remove('done'), 900);
}

// Pressing a button must not disturb a text selection.
body.addEventListener('mousedown', e => {
  if (e.target.classList.contains('copy')) e.preventDefault();
});

// Click a cell to see its full value below; Ctrl+C copies it.
// No redraw here, so selected text stays selected.
body.addEventListener('click', e => {
  if (e.target === copyRow) {
    const cell = copyRow.closest('.row').querySelector('.td');
    if (cell) copy(copyRow, rowText(+cell.dataset.r));
    return;
  }
  const td = e.target.closest('.td');
  if (!td) return;
  if (e.target === copyCell) {
    copy(copyCell, rows[+td.dataset.r][+td.dataset.c] || '');
    return;
  }
  selected = { r: +td.dataset.r, c: +td.dataset.c };
  body.querySelector('.sel')?.classList.remove('sel');
  td.classList.add('sel');
  showCell();
  if (getSelection().isCollapsed) scroller.focus({ preventScroll: true });
});

// Double-click selects the whole cell.
body.addEventListener('dblclick', e => {
  const td = e.target.closest('.td');
  if (!td || e.target === copyCell) return;
  const button = copyCell.parentNode === td;
  paint(td, rows[+td.dataset.r][+td.dataset.c] || '', +td.dataset.c); // undo any "…" shortening
  getSelection().selectAllChildren(td);
  if (button) td.append(copyCell);
});

// Right-click menu: copy the selection, the cell or the row. Hovering an item
// outlines what it will copy, like the copy buttons do.
const menu = document.createElement('div');
menu.id = 'menu';
menu.hidden = true;
document.body.append(menu);
let picked = [];

function pick(...els) {
  picked.forEach(el => el.classList.remove('pick'));
  picked = els;
  els.forEach(el => el.classList.add('pick'));
}

function closeMenu() {
  menu.hidden = true;
  menu.classList.remove('columns');
  pick();
}

function addItem(label, action, outlined = []) {
  const item = document.createElement('div');
  item.className = 'item';
  item.textContent = label;
  item.addEventListener('mouseenter', () => pick(...outlined));
  item.addEventListener('mouseleave', () => pick());
  item.addEventListener('click', () => {
    closeMenu();
    action();
  });
  menu.append(item);
}

function openMenu(x, y) {
  menu.hidden = false;
  menu.style.left = Math.max(0, Math.min(x, innerWidth - menu.offsetWidth - 4)) + 'px';
  menu.style.top = Math.max(0, Math.min(y, innerHeight - menu.offsetHeight - 4)) + 'px';
}

body.addEventListener('contextmenu', e => {
  const row = e.target.closest('.row');
  if (!row) return;
  e.preventDefault();
  const td = e.target.closest('.td');
  const r = +row.querySelector('.td').dataset.r;
  const selection = String(getSelection());
  menu.replaceChildren();
  const copyItem = (label, text, outlined) =>
    addItem(label, () => vscode.postMessage({ type: 'copy', text }), outlined);
  if (selection) copyItem('Copy selection', selection);
  if (td) copyItem('Copy cell', rows[r][+td.dataset.c] || '', [td]);
  copyItem('Copy row', rowText(r), [row]);
  openMenu(e.clientX, e.clientY);
});

// Hiding columns: right-click a header, or tick several and use the bar that appears.
// Hidden columns are saved per header row, like the order.
function setHidden(list) {
  state.hidden = list;
  chosen.clear();
  // A filter or sort on a hidden column would change the rows out of sight.
  for (const c of list) delete state.f[c];
  if (list.includes(state.col)) state.col = -1;
  if (selected && list.includes(selected.c)) selected = null;
  vscode.postMessage({ type: 'hidden', key: JSON.stringify(header), hidden: list.length ? list : null });
  filterRow.replaceChildren();
  update();
  render();
  save();
}

// At least one column always stays.
const canHide = list => list.length < shown().length;
const hide = list => { if (canHide(list)) setHidden([...state.hidden, ...list]); };

const hiddenButton = document.createElement('button');
hiddenButton.id = 'show-hidden';
hiddenButton.hidden = true;
resetButton.before(hiddenButton);
// A checkbox per column, ticked when it is on screen. Stays open to change several.
function listColumns() {
  menu.replaceChildren();
  menu.classList.add('columns');
  const all = document.createElement('div');
  all.className = 'item';
  all.textContent = 'Show all columns';
  all.addEventListener('click', () => { setHidden([]); listColumns(); });
  menu.append(all);
  for (const c of state.order) {
    const item = document.createElement('label');
    item.className = 'item';
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.checked = !state.hidden.includes(c);
    box.disabled = box.checked && !canHide([c]);
    box.addEventListener('change', () => {
      const top = menu.scrollTop;
      if (box.checked) setHidden(state.hidden.filter(x => x !== c));
      else hide([c]);
      listColumns();
      menu.scrollTop = top;
    });
    item.append(box, header[c] || `column ${c + 1}`);
    menu.append(item);
  }
}
hiddenButton.addEventListener('click', () => {
  listColumns();
  const box = hiddenButton.getBoundingClientRect();
  openMenu(box.left, box.bottom + 2);
});

// Covers the toolbar while columns are ticked, so the table does not move under the pointer.
const columnBar = document.createElement('div');
columnBar.id = 'column-bar';
columnBar.hidden = true;
document.body.append(columnBar);
const columnCount = document.createElement('span');
const barButton = (label, action) => {
  const button = document.createElement('button');
  button.textContent = label;
  button.addEventListener('click', action);
  return button;
};
// The unticked columns beyond the leftmost (-1) or rightmost (1) ticked one.
function beyond(side) {
  const columns = shown();
  const at = columns.map((c, i) => chosen.has(c) ? i : -1).filter(i => i >= 0);
  return side < 0 ? columns.slice(0, at[0]) : columns.slice(at[at.length - 1] + 1);
}
const tickAll = list => { list.forEach(c => chosen.add(c)); renderHead(); };
const untickAll = () => { chosen.clear(); renderHead(); };
const leftButton = barButton('← Select all left', () => tickAll(beyond(-1)));
const rightButton = barButton('Select all right →', () => tickAll(beyond(1)));
const hideButton = barButton('Hide', () => hide([...chosen]));
columnBar.append(columnCount, leftButton, rightButton, hideButton, barButton('Cancel', untickAll));

function renderColumnTools() {
  hiddenButton.hidden = !state.hidden.length;
  hiddenButton.textContent = `${state.hidden.length} hidden ▾`;
  columnBar.hidden = !chosen.size;
  if (!chosen.size) return;
  columnBar.style.minHeight = $('bar').offsetHeight + 'px';
  columnCount.textContent = `${chosen.size} column${chosen.size > 1 ? 's' : ''} selected`;
  leftButton.disabled = !beyond(-1).length;
  rightButton.disabled = !beyond(1).length;
  hideButton.disabled = !canHide([...chosen]);
  hideButton.title = hideButton.disabled ? 'At least one column must stay' : '';
}

head.addEventListener('change', e => {
  const c = e.target.dataset.pick;
  if (c === undefined) return;
  e.target.checked ? chosen.add(+c) : chosen.delete(+c);
  renderHead();
});
head.addEventListener('contextmenu', e => {
  // The top left corner holds the options for the whole table.
  if (e.target.closest('.num')) {
    e.preventDefault();
    menu.replaceChildren();
    addItem(`${fitCells ? '✓ ' : ''}Don't clip cells`, () => setFitCells(!fitCells));
    openMenu(e.clientX, e.clientY);
    return;
  }
  const th = e.target.closest('.th');
  if (!th) return;
  e.preventDefault();
  const c = +th.dataset.c;
  const list = chosen.has(c) ? [...chosen] : [c];
  menu.replaceChildren();
  if (canHide(list)) addItem(list.length > 1 ? `Hide ${list.length} columns` : 'Hide column', () => hide(list));
  if (list.length === 1) addItem('Show distinct values', () => {
    state.f[c] = 'distinct()';
    clearTimeout(timer);
    apply();
  });
  if (state.hidden.length) addItem('Show all columns', () => setHidden([]));
  if (menu.children.length) openMenu(e.clientX, e.clientY);
});
window.addEventListener('keydown', e => {
  if (e.key === 'Escape' && chosen.size && menu.hidden && e.target.tagName !== 'INPUT') untickAll();
});
menu.addEventListener('contextmenu', e => e.preventDefault());
window.addEventListener('pointerdown', e => { if (!menu.contains(e.target)) closeMenu(); }, true);
window.addEventListener('keydown', e => { if (e.key === 'Escape') closeMenu(); });
window.addEventListener('blur', closeMenu);
window.addEventListener('resize', closeMenu);
// The column list stays through scrolls: showing or hiding a column causes them.
for (const area of [scroller, table]) {
  area.addEventListener('scroll', () => { if (!menu.classList.contains('columns')) closeMenu(); });
}

window.addEventListener('keydown', e => {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key === 'f') { e.preventDefault(); search.select(); }
  if (mod && e.key === 'c' && selected && !String(getSelection()) && document.activeElement.tagName !== 'INPUT') {
    vscode.postMessage({ type: 'copy', text: rows[selected.r][selected.c] || '' });
  }
});

// ⋮ menu and the help panel.
const moreMenu = $('moremenu'), helpPanel = $('help');
const HELP = `<h2>CSV Lite help</h2>
<h3>Search box (top)</h3>
<p>Type words: rows must contain all of them (or any, if "Match all words" is unticked). <code>"quoted words"</code> stay together. Accents and case are ignored.</p>
<p>A space inside quotes marks the edge of a word: <code>" pf"</code> finds words starting with "pf", <code>"pf "</code> words ending with it, <code>" pf "</code> the word on its own. A single letter is always a word on its own.</p>
<p>Tick "Spaces count" to get the same without quotes: a space before what you type means a word starts there, a space after means it ends there. Applies to this box and the column filters.</p>
<h3>Compare two columns in the search box</h3>
<table>
<tr><td><code>colA[1] = colB[1]</code></td><td>first word of column <code>colA</code> equals first word of column <code>colB</code> (use your own column names)</td></tr>
<tr><td><code>colA[1] != colB[1]</code></td><td>the first words differ</td></tr>
<tr><td><code>colA = colB</code></td><td>whole cells compared</td></tr>
<tr><td><code>[n]</code></td><td>nth word, counting from 1. <code>[-1]</code> is the last word.</td></tr>
</table>
<p>Column names are not case-sensitive. A missing or empty word never equals anything, so <code>=</code> hides the row and <code>!=</code> shows it. The box gets a blue outline when it is read as a comparison, and red when it looks like one but a column name is unknown. Anything else is a normal text search. Works together with the column filters.</p>
<h3>Column filters (row under the header)</h3>
<table>
<tr><td><code>text</code></td><td>cell contains the words</td></tr>
<tr><td><code>&gt;0.9</code> <code>&lt;=5</code> <code>&gt;1 &lt;10</code></td><td>number conditions, all must hold</td></tr>
<tr><td><code>distinct()</code></td><td>one row per different value of this column (the first one in the file), most common first, with the number of rows it stands for. <code>distinct(cr)</code> first keeps cells containing "cr". Also in the column's right-click menu. Clear the box to go back.</td></tr>
<tr><td><code>=a|b</code></td><td>cell equals any of the values. Columns with few repeated values (a type, a category) show a list to tick when you click their filter.</td></tr>
<tr><td><code>=text</code> / <code>!=text</code></td><td>cell equals / does not equal the text exactly</td></tr>
<tr><td><code>!text</code></td><td>cell does not contain the text</td></tr>
<tr><td><code>!=</code></td><td>cell is not empty</td></tr>
<tr><td><code>=@column</code> / <code>!=@column</code></td><td>cell equals / differs from that column in the same row</td></tr>
</table>
<h3>Columns</h3>
<p>Long cells are clipped. Right-click the top left corner and pick "Don't clip cells" to have columns fit the text on screen instead, resizing as you scroll. Drag a header edge to set a width by hand. Drag a header to reorder. Tick a header's checkbox to select columns.</p>`;
$('helptext').innerHTML = HELP;
const closeHelp = () => { helpPanel.hidden = true; };
$('more').addEventListener('click', e => { e.stopPropagation(); moreMenu.hidden = !moreMenu.hidden; });
$('helpitem').addEventListener('click', () => { moreMenu.hidden = true; helpPanel.hidden = false; });
$('helpclose').addEventListener('click', closeHelp);
helpPanel.addEventListener('click', e => { if (e.target === helpPanel) closeHelp(); });
document.addEventListener('click', e => { if (!moreMenu.contains(e.target)) moreMenu.hidden = true; });
window.addEventListener('keydown', e => { if (e.key === 'Escape') { closeHelp(); moreMenu.hidden = true; } });

$('astext').addEventListener('click', () => vscode.postMessage({ type: 'openAsText' }));
// The browser page starts from the current search, filters, sort and theme.
$('browser').addEventListener('click', () => {
  save();
  vscode.postMessage({ type: 'openInBrowser', state,
    theme: { css: document.documentElement.style.cssText, kind: document.body.className } });
});

window.addEventListener('message', ({ data }) => {
  if (data.type === 'data') {
    try { load(data.bytes, data.tsv, data.orders, data.hidden, data.fit); }
    catch (err) { info.textContent = 'Could not read file: ' + err.message; }
  }
  if (data.type === 'error') info.textContent = data.message;
});
vscode.postMessage({ type: 'ready' });
