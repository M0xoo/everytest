// Its port is open at once, but for a while it only says that it is not ready.
import { createServer } from 'node:http';

const began = Date.now();
createServer((request, response) => {
  const isReady = Date.now() - began > 1500;
  response.writeHead(isReady ? 200 : 503).end(isReady ? 'ready' : 'starting');
}).listen(4311);
