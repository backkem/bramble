// A static file server for the built page, after wasmnet's own (`web/scripts/serve.mjs` there):
//
//   node scripts/serve.mjs [DIR] [PORT] [BASE]     (defaults: dist 8080 /bramble/)
//
// Serves DIR under the path BASE. Also the test's server.

import { createReadStream, existsSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.txt': 'text/plain; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.jpg': 'image/jpeg',
  '.mp4': 'video/mp4',
  '.woff2': 'font/woff2',
};

/** Starts a server for `dir` under `base`; resolves to it once listening. */
export function serve(dir, { port = 8080, base = '/bramble/', host = '127.0.0.1' } = {}) {
  const root = resolve(dir);
  const server = createServer((req, res) => {
    const url = new URL(req.url ?? '/', 'http://x');
    if (url.pathname === base.replace(/\/$/, '')) {
      res.writeHead(301, { location: base }).end();
      return;
    }
    if (!url.pathname.startsWith(base)) {
      res.writeHead(404).end();
      return;
    }
    let file = join(root, decodeURIComponent(url.pathname.slice(base.length)));
    if (existsSync(file) && statSync(file).isDirectory()) file = join(file, 'index.html');
    if (!(file === root || file.startsWith(root + sep)) || !existsSync(file)) {
      res.writeHead(404).end();
      return;
    }
    // A film is asked for in parts.
    const size = statSync(file).size;
    const part = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
    const start = part ? Number(part[1]) : 0;
    const end = part?.[2] ? Math.min(Number(part[2]), size - 1) : size - 1;
    if (start > end) {
      res.writeHead(416, { 'content-range': `bytes */${size}` }).end();
      return;
    }
    res.writeHead(part ? 206 : 200, {
      'content-type': TYPES[extname(file)] ?? 'application/octet-stream',
      'accept-ranges': 'bytes',
      'content-length': end - start + 1,
      ...(part ? { 'content-range': `bytes ${start}-${end}/${size}` } : {}),
    });
    createReadStream(file, { start, end }).pipe(res);
  });
  return new Promise((r) => server.listen(port, host, () => r(server)));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [dir = 'dist', port = '8080', base = '/bramble/'] = process.argv.slice(2);
  const server = await serve(dir, { port: Number(port), base });
  console.log(`serving ${dir} at http://127.0.0.1:${server.address().port}${base}`);
}
