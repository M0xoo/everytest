// A shop that writes down everything it is asked, in heard.log.
import { createHash } from 'node:crypto';
import { appendFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';

writeFileSync('heard.log', '');
createServer(async (request, response) => {
  const parts = [];
  for await (const part of request) parts.push(part);
  const body = Buffer.concat(parts);
  // The engine only looks whether anyone is there.
  if (request.headers['user-agent'] || body.length) {
    const type = request.headers['content-type']?.split(';')[0] ?? '-';
    const content = type === 'multipart/form-data' ? 'a form with a file' : body.length > 200 ? createHash('sha256').update(body).digest('hex') : body;
    appendFileSync('heard.log', `${request.method} ${request.url} ${type} ${content}\n`);
  }
  if (request.method === 'POST') return response.writeHead(201, { 'content-type': 'text/plain' }).end(`${body.length} bytes`);
  response.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>Shop</title>
<body style="font: 20px monospace"><label>What <input></label><button>Buy</button><p role="status"></p><script>
  document.querySelector('button').onclick = async () => {
    const answer = await fetch('/orders', { method: 'POST', body: document.querySelector('input').value });
    document.querySelector('p').textContent = 'ordered: ' + await answer.text();
  };
</script>`);
}).listen(4327, '127.0.0.1');
