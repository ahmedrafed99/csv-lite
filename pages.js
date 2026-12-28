// The HTML around the interface (crates/ui, built into dist/), which does the rest.

// The viewer's messages that change the saved layout.
const LAYOUT_MESSAGES = ['order', 'hidden', 'fit'];

// JSON that is safe inside a <script> element.
const json = value => JSON.stringify(value).replace(/</g, '\\u003c');
const escapeHtml = s => s.replace(/[&<>"]/g, c => `&#${c.charCodeAt(0)};`);

// What the page is, then the WebAssembly program that draws it.
const loader = (page, script, program, nonce) => `<script type="application/json" id="page">${json(page)}</script>
<script type="module"${nonce ? ` nonce="${nonce}"` : ''}>import init from '${script}'; init(${
  program ? `{ module_or_path: '${program}' }` : ''});</script>`;

const document = (title, theme, css, body) => `<!DOCTYPE html>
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

// The browser page's tab bar.
const shellPage = (theme, { shellCss }) =>
  document('CSV Lite', theme, shellCss, loader({ page: 'shell', app: false, source: 'files' }, './app.js'));

// The table of one file in the browser page.
function viewerPage({ id, name, state, stamp }, theme, { viewerCss }) {
  const page = { page: 'viewer', source: 'files', id, name, app: false, excel: false, stamp, state: state ?? null };
  return document(name, theme, viewerCss, loader(page, './app.js'));
}

module.exports = { LAYOUT_MESSAGES, loader, shellPage, viewerPage };
