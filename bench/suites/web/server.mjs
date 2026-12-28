import { createReadStream } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join, normalize } from 'node:path';

const app = join(import.meta.dirname, '../../todomvc/app');
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' };
createServer((request, response) => {
  const path = normalize(new URL(request.url, 'http://app').pathname);
  const file = path === '/' ? '/index.html' : path;
  const stream = createReadStream(join(app, file));
  stream.on('open', () => response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' }));
  stream.on('error', () => response.writeHead(404).end());
  stream.pipe(response);
}).listen(4199, '127.0.0.1');
