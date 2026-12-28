// The "Open in browser" page: a small server on 127.0.0.1 showing one tab per CSV file.
// Only files handed to add() can be read, and every address starts with a secret token.
const http = require('http');

// JSON that is safe inside a <script> element.
const json = value => JSON.stringify(value).replace(/</g, '\\u003c');
const escapeHtml = s => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`);

// The viewer's messages that change the saved layout.
const LAYOUT_MESSAGES = ['order', 'hidden', 'fit'];

// Runs in a tab's frame, before viewer.js: answers it the way the extension would.
function standIn(page) {
  const key = 'csv-lite:' + page.id;
  let saved = null;
  try { saved = JSON.parse(sessionStorage.getItem(key)); } catch {}
  const send = async () => {
    try {
      const response = await fetch('data?id=' + page.id, { cache: 'no-store' });
      if (!response.ok) throw new Error(await response.text());
      const bytes = new Uint8Array(await response.arrayBuffer());
      const layout = await (await fetch('layout', { cache: 'no-store' })).json();
      window.postMessage({ type: 'data', bytes, tsv: page.tsv, ...layout }, location.origin);
    } catch (err) {
      window.postMessage({ type: 'error', message: 'Could not read file: ' + err.message }, location.origin);
    }
  };
  window.acquireVsCodeApi = () => ({
    // The tab's own state wins until "Open in browser" is clicked again (a new stamp).
    getState: () => saved && saved.stamp === page.stamp ? saved.state : page.state,
    setState: state => {
      try { sessionStorage.setItem(key, JSON.stringify({ stamp: page.stamp, state })); } catch {}
    },
    postMessage: msg => {
      if (msg.type === 'ready') send();
      if (page.layoutMessages.includes(msg.type)) {
        fetch('layout', { method: 'POST', body: JSON.stringify(msg) });
      }
      if (msg.type === 'copy') navigator.clipboard.writeText(msg.text);
    },
  });
  window.addEventListener('message', ({ data }) => { if (data.csvLite === 'reload') send(); });
}

// Runs in the outer page: the tab bar, and one frame per file that has been looked at.
function tabs() {
  const bar = document.getElementById('tabs'), area = document.getElementById('frames');
  const offline = document.getElementById('offline'), empty = document.getElementById('empty');
  const frames = new Map(); // id -> { el, stamp }
  const KEY = 'csv-lite:active';
  let files = [], active = null, lost = false;
  try { active = sessionStorage.getItem(KEY); } catch {}

  function show() {
    if (!files.some(f => f.id === active)) active = files.length ? files[files.length - 1].id : null;
    try { sessionStorage.setItem(KEY, active || ''); } catch {}
    for (const [id, frame] of frames) {
      const file = files.find(f => f.id === id);
      if (file && file.stamp === frame.stamp) continue;
      frame.el.remove();
      frames.delete(id);
    }
    if (active && !frames.has(active)) {
      const el = document.createElement('iframe');
      el.src = 'view?id=' + active;
      el.allow = 'clipboard-write';
      area.append(el);
      frames.set(active, { el, stamp: files.find(f => f.id === active).stamp });
    }
    // visibility, not display: a hidden frame keeps its size and scroll position.
    for (const [id, frame] of frames) frame.el.style.visibility = id === active ? 'visible' : 'hidden';
    frames.get(active)?.el.focus();
    bar.replaceChildren(...files.map(file => {
      const tab = document.createElement('div');
      tab.className = file.id === active ? 'tab on' : 'tab';
      tab.dataset.id = file.id;
      tab.title = file.path;
      const close = document.createElement('button');
      close.textContent = '×';
      close.title = 'Close tab';
      tab.append(file.name, close);
      return tab;
    }));
    empty.hidden = files.length > 0;
    document.title = files.find(f => f.id === active)?.name || 'CSV Lite';
  }

  const close = id => fetch('close?id=' + id, { method: 'POST' });
  bar.addEventListener('click', e => {
    const tab = e.target.closest('.tab');
    if (!tab) return;
    if (e.target.tagName === 'BUTTON') close(tab.dataset.id);
    else { active = tab.dataset.id; show(); }
  });
  bar.addEventListener('auxclick', e => { // middle click closes, as in browsers and VS Code
    const tab = e.target.closest('.tab');
    if (tab && e.button === 1) close(tab.dataset.id);
  });

  const reload = id => frames.get(id)?.el.contentWindow.postMessage({ csvLite: 'reload' }, location.origin);
  const events = new EventSource('events');
  events.onopen = () => {
    offline.hidden = true;
    if (lost) for (const id of frames.keys()) reload(id); // files may have changed meanwhile
    lost = false;
  };
  events.onerror = () => { offline.hidden = false; lost = true; };
  events.onmessage = e => {
    const msg = JSON.parse(e.data);
    if (msg.type === 'changed') return reload(msg.id);
    files = msg.files;
    if (msg.focus) active = msg.focus;
    show();
  };
}

const page = (title, theme, css, body) => `<!DOCTYPE html>
<html style="${escapeHtml(theme.css || '')}">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escapeHtml(title)}</title>
<style>
:root { color-scheme: ${/vscode-(high-contrast-)?light/.test(theme.kind || '') ? 'light' : 'dark'}; }
${css}</style>
</head>
<body>
${body}
</body>
</html>`;

const SHELL_CSS = `
html, body { height: 100%; margin: 0; }
body { display: flex; flex-direction: column; overflow: hidden;
  font: 13px var(--vscode-font-family, "Segoe UI", sans-serif);
  color: var(--vscode-foreground, #ccc); background: var(--vscode-editor-background, #1e1e1e); }
#tabs { display: flex; flex: none; overflow-x: auto; scrollbar-width: none;
  background: var(--vscode-editorGroupHeader-tabsBackground, #252526); }
.tab { display: flex; align-items: center; gap: 8px; flex: none; padding: 6px 8px 6px 12px; cursor: pointer;
  user-select: none; border-right: 1px solid var(--vscode-tab-border, #1e1e1e); border-top: 2px solid transparent;
  color: var(--vscode-tab-inactiveForeground, #999); }
.tab.on { color: var(--vscode-tab-activeForeground, #fff); border-top-color: var(--vscode-focusBorder, #007fd4);
  background: var(--vscode-editor-background, #1e1e1e); }
.tab button { border: 0; background: none; color: inherit; font-size: 16px; line-height: 1; padding: 0 3px;
  cursor: pointer; border-radius: 3px; }
.tab button:hover { background: rgba(128, 128, 128, .3); }
#frames { flex: 1; position: relative; min-height: 0; }
iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; }
#offline { padding: 5px 12px; background: var(--vscode-inputValidation-warningBackground, #5a4a12); }
#empty { padding: 24px; opacity: .7; }
[hidden] { display: none !important; }`;

const SHELL = `<div id="tabs"></div>
<div id="offline" hidden>Not connected to VS Code. It reconnects by itself once the editor is open again.</div>
<div id="empty" hidden>No files open. Click "Open in browser" on a CSV in VS Code.</div>
<div id="frames"></div>
<script>(${tabs})();</script>`;

// assets(): { css, script, body } of the viewer. read(id): the file's bytes.
// layout(): the saved layout. saveLayout(msg), closed(id): tell the extension.
function createServer({ token, assets, read, layout, saveLayout, closed }) {
  const files = new Map(); // id -> { id, name, path, tsv, state, stamp }
  const clients = new Set(), waiting = new Set();
  let theme = {}, port = 0;

  const list = () => [...files.values()].map(({ id, name, path, stamp }) => ({ id, name, path, stamp }));
  const emit = msg => { for (const res of clients) res.write(`data: ${JSON.stringify(msg)}\n\n`); };

  async function handle(req, res) {
    const reply = (status, type, body) => {
      res.writeHead(status, { 'Content-Type': type, 'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer' });
      res.end(body);
    };
    const url = new URL(req.url, 'http://127.0.0.1');
    const [, key, route, ...rest] = url.pathname.split('/');
    // The Host check stops other websites reaching the server through a renamed address.
    if (req.headers.host !== `127.0.0.1:${port}` || key !== token || rest.length) {
      return reply(404, 'text/plain', 'Not found');
    }
    const file = files.get(url.searchParams.get('id'));
    if (route === '') return reply(200, 'text/html; charset=utf-8', page('CSV Lite', theme, SHELL_CSS, SHELL));
    if (route === 'events') {
      res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-store' });
      res.write(`retry: 1000\ndata: ${JSON.stringify({ type: 'files', files: list() })}\n\n`);
      clients.add(res);
      req.on('close', () => clients.delete(res));
      for (const done of waiting) done(true);
      return;
    }
    if (route === 'layout' && req.method === 'GET') return reply(200, 'application/json', JSON.stringify(layout()));
    if (route === 'layout' && req.method === 'POST') {
      let body = '';
      for await (const chunk of req) {
        body += chunk;
        if (body.length > 1e6) return reply(413, 'text/plain', 'Too large');
      }
      saveLayout(JSON.parse(body));
      return reply(204, 'text/plain', '');
    }
    if (!file) return reply(404, 'text/plain', 'This file is no longer open');
    if (route === 'close' && req.method === 'POST') {
      files.delete(file.id);
      closed(file.id);
      emit({ type: 'files', files: list() });
      return reply(204, 'text/plain', '');
    }
    if (route === 'data') return reply(200, 'application/octet-stream', Buffer.from(await read(file.id)));
    if (route === 'view') {
      const { css, script, body } = await assets();
      const { id, tsv, state, stamp } = file;
      return reply(200, 'text/html; charset=utf-8', page(file.name, theme, css, `${body}
<script>(${standIn})(${json({ id, tsv, state, stamp, layoutMessages: LAYOUT_MESSAGES })});</script>
<script>${script.replace(/<\/script/gi, '<\\/script')}</script>`));
    }
    reply(404, 'text/plain', 'Not found');
  }

  const server = http.createServer((req, res) => handle(req, res).catch(err => {
    if (!res.headersSent) res.writeHead(500, { 'Content-Type': 'text/plain' });
    res.end(String(err.message || err));
  }));

  const listenOn = number => new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(number, '127.0.0.1', () => { server.off('error', reject); resolve(); });
  });

  return {
    // Takes the wanted port, or any free one when it is taken. Returns the one in use.
    async listen(wanted) {
      await listenOn(wanted).catch(() => listenOn(0));
      return port = server.address().port;
    },
    url: () => `http://127.0.0.1:${port}/${token}/`,
    add(file, { focus = false, theme: colors } = {}) {
      if (colors) theme = colors;
      files.set(file.id, file);
      emit({ type: 'files', files: list(), focus: focus ? file.id : undefined });
    },
    changed: id => emit({ type: 'changed', id }),
    // Is a browser page listening? Gives one that is reconnecting up to "ms" to show up.
    connected(ms = 0) {
      if (clients.size || !ms) return Promise.resolve(clients.size > 0);
      return new Promise(resolve => {
        const done = found => { clearTimeout(timer); waiting.delete(done); resolve(found); };
        const timer = setTimeout(done, ms, false);
        waiting.add(done);
      });
    },
    close() {
      for (const res of clients) res.end();
      server.close();
      server.closeAllConnections?.();
    },
  };
}

module.exports = { createServer, LAYOUT_MESSAGES };
