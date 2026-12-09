const vscode = require('vscode');

function activate(context) {
  const provider = {
    openCustomDocument: uri => ({ uri, dispose() {} }),

    resolveCustomEditor(document, panel) {
      const { uri } = document;
      const media = vscode.Uri.joinPath(context.extensionUri, 'media');
      const webview = panel.webview;
      webview.options = { enableScripts: true, localResourceRoots: [media] };

      const send = async () => {
        try {
          const bytes = await vscode.workspace.fs.readFile(uri);
          // Copy into a plain Uint8Array: a Node Buffer arrives in the webview as a JSON object.
          webview.postMessage({ type: 'data', bytes: new Uint8Array(bytes), tsv: /\.tsv$/i.test(uri.path),
            orders: context.globalState.get('orders', {}) });
        } catch (err) {
          webview.postMessage({ type: 'error', message: String(err.message || err) });
        }
      };

      webview.onDidReceiveMessage(msg => {
        if (msg.type === 'ready') send();
        if (msg.type === 'order') {
          // Saved column orders, keyed by the file's header row.
          const orders = { ...context.globalState.get('orders', {}) };
          if (msg.order) orders[msg.key] = msg.order;
          else delete orders[msg.key];
          context.globalState.update('orders', orders);
        }
        if (msg.type === 'openAsText') vscode.commands.executeCommand('vscode.openWith', uri, 'default');
        if (msg.type === 'copy') vscode.env.clipboard.writeText(msg.text);
      });

      // Reload when the file changes on disk (debounced).
      const name = uri.path.split('/').pop().replace(/[*?{}[\]]/g, '?');
      const watcher = vscode.workspace.createFileSystemWatcher(
        new vscode.RelativePattern(vscode.Uri.joinPath(uri, '..'), name));
      let timer;
      const reload = () => { clearTimeout(timer); timer = setTimeout(send, 300); };
      watcher.onDidChange(reload);
      watcher.onDidCreate(reload);
      panel.onDidDispose(() => { clearTimeout(timer); watcher.dispose(); });

      const src = file => webview.asWebviewUri(vscode.Uri.joinPath(media, file));
      webview.html = `<!DOCTYPE html>
<html>
<head>
<meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src ${webview.cspSource} 'unsafe-inline'; script-src ${webview.cspSource};">
<link rel="stylesheet" href="${src('viewer.css')}">
</head>
<body>
<div id="bar">
  <input id="search" type="search" placeholder="Search all columns">
  <label id="allwords" title="Ticked: only rows containing every word. Unticked: rows with any of the words, best matches first."><input type="checkbox" id="all" checked> Match all words</label>
  <span id="info">Loading…</span>
  <button id="clear" hidden>Clear filters</button>
  <button id="reset" hidden>Reset columns</button>
  <button id="astext">Open as text</button>
</div>
<div id="frame"><div id="table"><div id="wide"><div id="sticky"><div id="head"></div><div id="filters"></div></div><div id="scroller" tabindex="0"><div id="body"></div></div></div></div><div id="vbar"><div id="thumb"></div></div></div>
<div id="cell"></div>
<script src="${src('viewer.js')}"></script>
</body>
</html>`;
    }
  };

  context.subscriptions.push(vscode.window.registerCustomEditorProvider('csvLite.table', provider));
}

module.exports = { activate };
