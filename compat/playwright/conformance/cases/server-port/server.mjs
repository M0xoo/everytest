import { createServer } from 'node:http';

createServer((request, response) => {
  // an error is fine for a server that is known by its port
  response.writeHead(request.url === '/' ? 500 : 200, { 'content-type': 'text/html' }).end(`<h1>${request.url === '/told' ? process.env.PLAYWRIGHT_TEST_BASE_URL : request.url}</h1>`);
}).listen(4312);
