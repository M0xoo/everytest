import { createServer } from 'node:http';

createServer((request, response) => {
  response.setHeader('content-type', 'text/html');
  response.end(`<h1>Shop</h1><button onclick="document.querySelector('p').textContent = 'ordered'">Order</button><p>nothing</p>`);
}).listen(process.env.PORT, '127.0.0.1');
