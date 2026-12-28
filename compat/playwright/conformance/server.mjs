import { createServer } from 'node:http';
import { gzipSync } from 'node:zlib';

const page = (body) => `<!doctype html><title>Conformance</title><body>${body}`;
const PAGES = {
  '/': page('<h1>Home</h1><a href="/form">Form</a><p id="late"></p><script>setTimeout(() => (late.textContent = "arrived"), 150)</script>'),
  '/form': page(`<form onsubmit="event.preventDefault(); done.textContent = 'Hello ' + who.value + (agree.checked ? '!' : '?')">
    <label>Name <input id="who"></label><label><input type="checkbox" id="agree"> Agree</label>
    <label>Colour <select id="colour"><option>Red</option><option value="b">Blue</option></select></label>
    <button>Send</button><button type="button" disabled>Never</button></form><p id="done" role="status"></p>
    <ul><li>One</li><li>Two</li><li hidden>Three</li></ul>`),
  '/cookie': page('<p id="seen"></p><script>seen.textContent = document.cookie || "none"; document.cookie = "visited=yes"</script>'),
};
const api = async (request, response, url) => {
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  const answer = (status, headers, body = '') => response.writeHead(status, headers).end(body);
  const { 'content-type': type = null, authorization = null, cookie = null, 'x-extra': extra = null } = request.headers;
  switch (url.pathname) {
    case '/api/echo': {
      const body = Buffer.concat(chunks).toString();
      const boundary = type?.match(/boundary=(.*)/)?.[1];
      const seen = { method: request.method, query: url.search, type: boundary ? type.split(';')[0] : type, authorization, cookie, extra, body: boundary ? body.replaceAll(boundary, '#') : body };
      return answer(200, { 'content-type': 'application/json' }, JSON.stringify(seen));
    }
    case '/api/zipped': return answer(200, { 'content-encoding': 'gzip' }, gzipSync('unzipped'));
    case '/api/login': return answer(204, { 'set-cookie': ['token=secret; Path=/; HttpOnly', 'old=1; Path=/', 'deep=1; Path=/elsewhere'] });
    case '/api/logout': return answer(204, { 'set-cookie': 'token=; Path=/; Max-Age=0' });
    case '/api/moved': return answer(Number(url.searchParams.get('status')), { location: '/api/echo' });
    case '/api/loop': return answer(302, { location: '/api/loop' });
    case '/api/private': return authorization ? answer(200, {}, authorization) : answer(401, { 'www-authenticate': 'Basic realm="x"' });
    case '/api/broken': return answer(500, {}, 'the database is on fire');
    case '/api/slow': return undefined;
    default: return answer(404, {});
  }
};
createServer((request, response) => {
  const url = new URL(request.url, 'http://127.0.0.1:4197');
  if (url.pathname.startsWith('/api/')) return api(request, response, url);
  const body = PAGES[request.url];
  response.writeHead(body ? 200 : 404, { 'content-type': 'text/html' }).end(body ?? page('Not found'));
}).listen(4197, '127.0.0.1');
