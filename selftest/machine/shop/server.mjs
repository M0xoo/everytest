import { createServer } from 'node:http';
import { hostname } from 'node:os';

let orders = 0;
createServer((request, response) => {
  if (request.method === 'POST') orders++;
  response.setHeader('content-type', 'text/html');
  response.end(`<h1>Shop on ${hostname()}</h1><form method="post"><button>Order</button></form><p>${orders} orders</p>`);
}).listen(process.env.PORT, '127.0.0.1');
