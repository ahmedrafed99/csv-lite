// The "Open in browser" page: a small server on 127.0.0.1 showing one tab per CSV file.
// Only files handed to add() can be read, and every address starts with a secret token.
const http = require('http');

const { LAYOUT_MESSAGES, viewerPage, shellPage } = require('./pages');

// assets(): { viewerCss, shellCss, script, program } of the interface. read(id): the file's bytes.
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
    if (route === '') return reply(200, 'text/html; charset=utf-8', shellPage(theme, await assets()));
    if (route === 'app.js') return reply(200, 'text/javascript; charset=utf-8', (await assets()).script);
    if (route === 'app_bg.wasm') return reply(200, 'application/wasm', Buffer.from((await assets()).program));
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
      return reply(200, 'text/html; charset=utf-8', viewerPage(file, theme, await assets()));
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
