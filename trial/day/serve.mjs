// The app as it is, on the port that its tests know.
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, normalize } from 'node:path';

const app = join(import.meta.dirname, 'app');
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' };
const files = new Map();
createServer((request, response) => {
  const path = normalize(new URL(request.url, 'http://app').pathname), file = path === '/' ? '/index.html' : path;
  try {
    if (!files.has(file)) files.set(file, readFileSync(join(app, file)));
    response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' }).end(files.get(file));
  } catch {
    response.writeHead(404).end();
  }
}).listen(4199, '127.0.0.1');
