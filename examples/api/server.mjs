import http from 'node:http';

const todos = new Map();
let next = 1;

http.createServer(async (request, response) => {
  const answer = (status, body) => response.writeHead(status, { 'content-type': 'application/json' }).end(body && JSON.stringify(body));
  const { pathname, searchParams } = new URL(request.url, 'http://localhost');
  if (pathname === '/health') return answer(200, { ok: true });
  if (request.headers.authorization !== 'Bearer test-token') return answer(401, { error: 'who are you?' });
  const id = Number(pathname.split('/')[2]);
  let text = '';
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
