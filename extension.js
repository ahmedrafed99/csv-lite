const vscode = require('vscode');
const crypto = require('crypto');
const { createServer, LAYOUT_MESSAGES } = require('./browser');
const { loader } = require('./pages');

const PORT = 47800;

// Call "changed" when the file changes on disk (debounced).
function watch(uri, changed) {
  const name = uri.path.split('/').pop().replace(/[*?{}[\]]/g, '?');
  const watcher = vscode.workspace.createFileSystemWatcher(
    new vscode.RelativePattern(vscode.Uri.joinPath(uri, '..'), name));
  let timer;
  const later = () => { clearTimeout(timer); timer = setTimeout(changed, 300); };
  watcher.onDidChange(later);
  watcher.onDidCreate(later);
  return { dispose() { clearTimeout(timer); watcher.dispose(); } };
}

// Saved column order and hidden columns, keyed by the file's header row,
// and "Don't clip cells", which applies to every file.
function saveLayout(context, msg) {
  if (msg.type === 'fit') return context.globalState.update('fit', msg.on);
  const [store, value] = msg.type === 'hidden' ? ['hidden', msg.hidden] : ['orders', msg.order];
  const all = { ...context.globalState.get(store, {}) };
  if (value) all[msg.key] = value;
  else delete all[msg.key];
  context.globalState.update(store, all);
}

const layout = context => ({
  orders: context.globalState.get('orders', {}),
  hidden: context.globalState.get('hidden', {}),
  fit: context.globalState.get('fit', false),
});

// The browser page: its server, and the files shown as tabs in it. The token, port and
// open files are kept per workspace, so an open page works again after VS Code restarts.
function browserView(context) {
  const saved = context.workspaceState.get('browser', {});
  const token = saved.token || crypto.randomBytes(16).toString('hex');
  const open = new Map(); // id -> { uri, state, stamp, watcher }
  let theme = saved.theme || {}, port = saved.port || PORT, server, starting, startedAt;

  const store = () => context.workspaceState.update('browser', {
    token, port, theme,
    files: [...open.values()].map(({ uri, state, stamp }) => ({ uri: uri.toString(), state, stamp })),
  });

  const read = async file => new TextDecoder().decode(await vscode.workspace.fs.readFile(file));
  const assets = async () => {
    const file = name => vscode.Uri.joinPath(context.extensionUri, 'dist', name);
    const [viewerCss, shellCss, script, program] = await Promise.all([read(file('viewer.css')), read(file('shell.css')),
      read(file('app.js')), vscode.workspace.fs.readFile(file('app_bg.wasm'))]);
    return { viewerCss, shellCss, script, program };
  };

  function add(uri, state, stamp, options) {
    const id = crypto.createHash('sha1').update(uri.toString()).digest('hex').slice(0, 8);
    const watcher = open.get(id)?.watcher || watch(uri, () => server.changed(id));
    open.set(id, { uri, state, stamp, watcher });
    const name = uri.path.split('/').pop();
    server.add({ id, name, path: uri.fsPath, tsv: /\.tsv$/i.test(name), state, stamp }, options);
  }

  async function start() {
    server = createServer({
      token, assets,
      read: id => vscode.workspace.fs.readFile(open.get(id).uri),
      layout: () => layout(context),
      saveLayout: msg => saveLayout(context, msg),
      closed: id => {
        open.get(id)?.watcher.dispose();
        open.delete(id);
        store();
      },
    });
    const got = await server.listen(port);
    // A second window finds the port taken and uses another; it keeps that one from then on.
    port = got;
    startedAt = Date.now();
    for (const file of saved.files || []) {
      add(vscode.Uri.parse(file.uri), file.state, file.stamp, { theme });
    }
    context.subscriptions.push({ dispose() {
      for (const { watcher } of open.values()) watcher.dispose();
      server.close();
    } });
  }
  const ready = () => starting ||= start().catch(err => { starting = null; throw err; });

  return {
    // Bring an already open page back to life.
    restore: () => saved.files?.length ? ready() : Promise.resolve(),

    async openFile(uri, msg) {
      await ready();
      theme = msg.theme;
      add(uri, msg.state, Date.now(), { focus: true, theme });
      await store();
      const openPage = () => vscode.env.openExternal(vscode.Uri.parse(server.url()));
      // Just after a restart, an open page needs a moment to reconnect.
      if (!await server.connected(Date.now() - startedAt < 3000 ? 2500 : 0)) return openPage();
      // A browser tab cannot be brought to the front from here, so say where the file went.
      const choice = await vscode.window.showInformationMessage(
        `CSV Lite: added ${uri.path.split('/').pop()} to the page in your browser.`, 'Open another page');
      if (choice) await openPage();
    },
  };
}

function activate(context) {
  const browser = browserView(context);
  const report = err => vscode.window.showErrorMessage(`CSV Lite: could not open in browser. ${err.message || err}`);
  browser.restore().catch(report);

  const provider = {
    openCustomDocument: uri => ({ uri, dispose() {} }),

    resolveCustomEditor(document, panel) {
      const { uri } = document;
      const dist = vscode.Uri.joinPath(context.extensionUri, 'dist');
      const webview = panel.webview;
      webview.options = { enableScripts: true, localResourceRoots: [dist] };

      const send = async () => {
        try {
          const bytes = await vscode.workspace.fs.readFile(uri);
          // Copy into a plain Uint8Array: a Node Buffer arrives in the webview as a JSON object.
          webview.postMessage({ type: 'data', bytes: new Uint8Array(bytes), tsv: /\.tsv$/i.test(uri.path),
            ...layout(context) });
        } catch (err) {
          webview.postMessage({ type: 'error', message: String(err.message || err) });
        }
      };

      webview.onDidReceiveMessage(msg => {
        if (msg.type === 'ready') send();
        if (LAYOUT_MESSAGES.includes(msg.type)) saveLayout(context, msg);
        if (msg.type === 'openAsText') vscode.commands.executeCommand('vscode.openWith', uri, 'default');
        if (msg.type === 'copy') vscode.env.clipboard.writeText(msg.text);
        if (msg.type === 'openInBrowser') browser.openFile(uri, msg).catch(report);
      });

      const watcher = watch(uri, send);
      panel.onDidDispose(() => watcher.dispose());

      const src = file => webview.asWebviewUri(vscode.Uri.joinPath(dist, file));
      const nonce = crypto.randomBytes(16).toString('base64');
      const page = { page: 'viewer', source: 'editor', id: 'editor', name: uri.path.split('/').pop(),
        app: true, excel: false, stamp: 0, state: null };
      webview.html = `<!DOCTYPE html>
<html>
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src ${webview.cspSource} 'unsafe-inline'; script-src ${webview.cspSource} 'nonce-${nonce}' 'wasm-unsafe-eval'; connect-src ${webview.cspSource};">
<link rel="stylesheet" href="${src('viewer.css')}">
</head>
<body>
${loader(page, src('app.js'), src('app_bg.wasm'), nonce)}
</body>
</html>`;
    }
  };

  context.subscriptions.push(vscode.window.registerCustomEditorProvider('csvLite.table', provider));
}

module.exports = { activate };
