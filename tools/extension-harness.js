// Runs extension.js without VS Code, to check it in any browser.
// Usage (after "sh tools/build.sh ui"):  node tools/extension-harness.js file.csv
// It prints the address of a page that behaves like the editor tab.
const fs = require('fs');
const http = require('http');
const path = require('path');
const Module = require('module');

const root = path.join(__dirname, '..');
const file = path.resolve(process.argv[2]);
const uriOf = fsPath => ({ fsPath, path: fsPath.replace(/\\/g, '/'), toString: () => fsPath });
const memory = () => {
  const data = {};
  return { data, get: (key, fallback) => key in data ? data[key] : fallback, update: (key, value) => { data[key] = value; } };
};
const inbox = [], sent = [];
let provider;

const vscode = {
  Uri: { joinPath: (base, ...parts) => uriOf(path.join(base.fsPath, ...parts)), parse: uriOf },
  RelativePattern: class {},
  workspace: {
    fs: { readFile: async uri => new Uint8Array(fs.readFileSync(uri.fsPath)) },
    createFileSystemWatcher: () => ({ onDidChange() {}, onDidCreate() {}, dispose() {} }),
  },
  window: {
    registerCustomEditorProvider: (_, p) => { provider = p; return { dispose() {} }; },
    showErrorMessage: message => sent.push({ error: message }),
    showInformationMessage: async message => { sent.push({ info: message }); },
  },
  env: {
    openExternal: async url => sent.push({ open: url.toString() }),
    clipboard: { writeText: async text => sent.push({ copy: text }) },
  },
  commands: { executeCommand: async (...args) => sent.push({ command: args[0] }) },
};
const load = Module._load;
Module._load = (name, ...rest) => name === 'vscode' ? vscode : load(name, ...rest);

const extension = require(path.join(root, 'extension.js'));
extension.activate({ extensionUri: uriOf(root), globalState: memory(), workspaceState: memory(), subscriptions: [] });

let receive;
const webview = {
  cspSource: "'self'",
  asWebviewUri: uri => '/' + path.relative(root, uri.fsPath).replace(/\\/g, '/'),
  onDidReceiveMessage: handler => { receive = handler; },
  postMessage: message => inbox.push(message.bytes ? { ...message, bytes: [...message.bytes] } : message),
};
provider.resolveCustomEditor({ uri: uriOf(file) }, { webview, onDidDispose() {} });

// Stands in for VS Code inside the page.
const api = `window.acquireVsCodeApi = () => ({
  getState: () => JSON.parse(sessionStorage.getItem('webview') || 'null') ?? undefined,
  setState: state => sessionStorage.setItem('webview', JSON.stringify(state)),
  postMessage: message => fetch('/message', { method: 'POST', body: JSON.stringify(message) }),
});
setInterval(async () => {
  for (const message of await (await fetch('/inbox')).json()) {
    if (message.bytes) message.bytes = new Uint8Array(message.bytes);
    window.postMessage(message, location.origin);
  }
}, 200);`;

const TYPES = { '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm' };
const server = http.createServer(async (req, res) => {
  const reply = (type, body) => { res.writeHead(200, { 'Content-Type': type }); res.end(body); };
  if (req.url === '/') {
    const nonce = webview.html.match(/'nonce-([^']+)'/)[1];
    return reply('text/html', webview.html.replace('<body>', `<body><script nonce="${nonce}" src="/api.js"></script>`));
  }
  if (req.url === '/api.js') return reply('text/javascript', api);
  if (req.url === '/inbox') return reply('application/json', JSON.stringify(inbox.splice(0)));
  if (req.url === '/sent') return reply('application/json', JSON.stringify(sent));
  if (req.url === '/message') {
    let body = '';
    for await (const chunk of req) body += chunk;
    const message = JSON.parse(body);
    sent.push(message);
    receive(message);
    return reply('text/plain', '');
  }
  if (req.url.startsWith('/dist/')) {
    const target = path.join(root, 'dist', path.basename(req.url));
    return reply(TYPES[path.extname(target)] || 'application/octet-stream', fs.readFileSync(target));
  }
  res.writeHead(404);
  res.end();
});
server.listen(0, '127.0.0.1', () => console.log(`Editor tab: http://127.0.0.1:${server.address().port}/`));
