import { appendFileSync } from 'node:fs';
import http from 'node:http';
import { join } from 'node:path';

const todos = new Map();
let next = 1;

http.createServer(async (request, response) => {
  const { pathname, searchParams } = new URL(request.url, 'http://localhost');
  let text = '';
  const answer = (status, body) => {
    // What it was asked and what it did, without the numbers that depend on the order of the tests.
    const asked = `${request.method} ${request.url.replace(/\/\d+/, '/*')} ${text && JSON.stringify(JSON.parse(text))}`;
    appendFileSync(join(process.env.EFFECTS, 'log'), `${asked} ${status}\n`);
    response.writeHead(status, { 'content-type': 'application/json' }).end(body && JSON.stringify(body));
  };
  if (pathname === '/forget') return todos.clear(), response.writeHead(204).end();
  if (pathname === '/health') return answer(200, { ok: true });
  if (request.headers.authorization !== 'Bearer test-token') return answer(401, { error: 'who are you?' });
  const id = Number(pathname.split('/')[2]);
  for await (const part of request) text += part;
  if (request.method === 'GET' && !id) {
    const done = searchParams.get('done');
    return answer(200, [...todos.values()].filter((todo) => done === null || String(todo.done) === done));
  }
  if (request.method === 'POST') {
    const { title } = JSON.parse(text || '{}');
    if (!title) return answer(422, { error: 'title is missing' });
    const todo = { id: next++, title, done: false };
    todos.set(todo.id, todo);
    return answer(201, todo);
  }
  if (!todos.has(id)) return answer(404, { error: 'no such todo' });
  if (request.method === 'PATCH') todos.set(id, { ...todos.get(id), ...JSON.parse(text) });
  if (request.method === 'DELETE') return todos.delete(id), answer(204);
  answer(200, todos.get(id));
}).listen(4311);
