import { createServer } from 'node:http';
const scripts = Array.from({ length: 12 }, (_, i) => `<script src="/s${i}.js" onerror="bad.push(${i})"></script>`).join('');
createServer((q, r) => q.url.startsWith('/s')
  ? r.writeHead(200, { 'content-type': 'text/javascript' }).end('window.ran = (window.ran ?? 0) + 1;' + ' '.repeat(20000))
  : r.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><title>t</title><script>window.bad = []</script>${scripts}<p>done</p>`)
).listen(4199, '127.0.0.1');
