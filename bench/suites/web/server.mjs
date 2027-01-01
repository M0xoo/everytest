import { appendFileSync, existsSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import { normalize } from 'node:path/posix';
import { browserAt } from './browser.mjs';

const app = join(import.meta.dirname, '../../todomvc/app');
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' };

// The app says what it stores, before it goes on: this is how a run is seen from outside, whatever the tool says about it.
const TELL = `<script>
  const page = Math.random().toString(36).slice(2), store = Storage.prototype.setItem;
  Storage.prototype.setItem = function (name, value) {
    store.call(this, name, value);
    const request = new XMLHttpRequest();
    request.open('POST', '/stored?page=' + page, false);
    request.send(value);
  };
</script>`;
const files = new Map();
function read(name) {
  if (!files.has(name)) {
    const content = readFileSync(join(app, name));
    files.set(name, name === '/index.html' ? content.toString().replace('</title>', () => `</title>${TELL}`) : content);
  }
  return files.get(name);
}

createServer(async (request, response) => {
  const { pathname, searchParams } = new URL(request.url, 'http://app');
  if (pathname === '/stored') {
    let text = '';
    for await (const part of request) text += part;
    const todos = JSON.parse(text).map(({ title, completed }) => `${title}${completed ? ' (done)' : ''}`);
    appendFileSync(join(process.env.EFFECTS, 'log'), `${searchParams.get('page')} [${todos.join(', ')}]\n`);
    return response.writeHead(204).end();
  }
  // Here the storage can be emptied while no app is open that stores its todos once more.
  if (pathname === '/empty') return response.writeHead(200, { 'content-type': 'text/html' }).end();
  const path = normalize(pathname);
  const file = path === '/' ? '/index.html' : path;
  // Looking takes time, so it is only done in runs that do not count.
  if (file === '/index.html' && existsSync(join(process.env.EFFECTS, 'look'))) {
    const browser = browserAt(request.socket.remotePort, 4199, request.headers['user-agent']);
    if (browser) appendFileSync(join(process.env.EFFECTS, 'browser'), `${browser}\n`);
  }
  try {
    const content = read(file);
    response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' }).end(content);
  } catch {
    response.writeHead(404).end();
  }
}).listen(4199, '127.0.0.1');
