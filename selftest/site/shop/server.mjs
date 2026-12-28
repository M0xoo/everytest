// The app that the examples of the docs test.
import { createServer } from 'node:http';

const PAGES = {
  '/cart': `<h1>Your cart</h1><button onclick="document.querySelector('output').textContent = 'Order placed'">Place order</button><output></output>`,
  '/checkout': `<h1>Checkout</h1><input aria-label="Email address" value="a@b.c"><button>Save order</button><button disabled>Pay now</button><script>fetch('/api/cart')</script>`,
};
const todos = [];

async function answer(request, response) {
  const [, id] = request.url.split('/todos');
  if (request.headers.authorization && request.headers.authorization !== 'Bearer test-token') return response.writeHead(401).end();
  if (request.method !== 'GET') {
    const data = JSON.parse(await new Response(request).text());
    if (request.method === 'POST') todos.push({ id: todos.length, done: false });
    Object.assign(todos[id ? Number(id.slice(1)) : todos.length - 1], data);
  }
  const todo = todos[id ? Number(id.slice(1)) : todos.length - 1];
  response.writeHead(request.method === 'POST' ? 201 : 200, { 'content-type': 'application/json' }).end(JSON.stringify(todo));
}

createServer((request, response) => {
  if (request.url.startsWith('/todos')) return answer(request, response);
  if (request.url === '/list') PAGES['/list'] = todos.map(({ title }) => `<p>${title}</p>`).join('');
  const body = PAGES[request.url];
  const status = body || request.url === '/' ? 200 : request.url.startsWith('/api') ? 500 : 404;
  response.writeHead(status, { 'content-type': 'text/html' }).end(`<!doctype html><title>Shop</title><main>${body ?? ''}</main>`);
}).listen(Number(process.env.PORT), 'localhost');
