// The application under test: pages that the specs write themselves, and an API that says what reached it.
import { createServer } from 'node:http';
import { watched, witness } from './witness.mjs';

const counts = new Map();

const read = async (request) => {
  let text = '';
  for await (const chunk of request.setEncoding('utf8')) text += chunk;
  return text;
};

async function answer(request, response) {
  const url = new URL(request.url, 'http://localhost');
  const { pathname, searchParams: query } = url;
  const send = (status, type, body, headers = {}) => {
    response.writeHead(status, { 'content-type': type, 'cache-control': 'no-store', ...headers });
    response.end(body);
  };
  const json = (value, status = 200, headers) => send(status, 'application/json', JSON.stringify(value), headers);
  const page = (body, status = 200) =>
    send(status, 'text/html; charset=utf-8', `<!doctype html><html><head><title>${query.get('title') ?? 'Page'}</title></head><body>${body}</body></html>`);

  if (pathname === '/html') return page(query.get('body') ?? '');
  if (pathname === '/seen' || pathname.startsWith('/effect/')) {
    const test = query.get('for');
    witness(request, url, await read(request));
    if (pathname === '/seen') return send(204, 'text/plain');
    if (pathname === '/effect/sign-in') {
      const cookies = { 'set-cookie': [`user=${query.get('name')}; Path=/`, 'proof=1; Path=/; HttpOnly; SameSite=Lax'] };
      return query.has('to') ? send(303, 'text/plain', '', { location: query.get('to'), ...cookies }) : send(200, 'text/plain', 'signed in', cookies);
    }
    if (pathname === '/effect/asked' || pathname === '/effect/later') return send(200, 'text/plain', 'from the server');
    if (pathname === '/effect/script.js') return send(200, 'text/javascript', `new Image().src = '/effect/asked?for=${test}&from=file'`);
    if (pathname === '/effect/moved') return send(302, 'text/plain', '', { location: query.get('to') });
    // A response with the headers that the test asks for, as `name: value`.
    const headers = {};
    for (const [name, value] of query.getAll('header').map((one) => one.split(/: (.*)/s))) headers[name] = [...(headers[name] ?? []), value];
    return send(200, 'text/html; charset=utf-8', `<!doctype html><html><head>${watched(test)}${query.get('head') ?? ''}<title>Watched</title></head><body>${query.get('body') ?? ''}</body></html>`, headers);
  }
  if (pathname === '/echo-page') {
    const { method, headers } = request;
    const said = { method, url: request.url, body: await read(request), x: headers['x-given'], authorization: headers.authorization };
    return page(`<pre id="echo">${JSON.stringify(said).replaceAll('<', '&lt;')}</pre>`);
  }
  if (pathname === '/api/echo') {
    const { method, headers } = request;
    const picked = Object.fromEntries(
      ['content-type', 'x-given', 'authorization', 'cookie', 'accept'].filter((name) => headers[name]).map((name) => [name, headers[name]]),
    );
    return json({ method, url: request.url, headers: picked, body: await read(request) });
  }
  if (pathname.startsWith('/api/status/')) return json({ status: pathname.slice(12) }, Number(pathname.slice(12)));
  if (pathname.startsWith('/page-status/')) return page(`<p>status</p>`, Number(pathname.slice(13)));
  if (pathname === '/api/slow') {
    const key = query.get('key');
    if (key) counts.set(key, (counts.get(key) ?? 0) + 1);
    return setTimeout(() => json({ slow: true }), Number(query.get('ms')));
  }
  if (pathname === '/api/counted') return json({ count: counts.get(query.get('key')) ?? 0 });
  if (pathname === '/api/count') {
    const key = query.get('key');
    counts.set(key, (counts.get(key) ?? 0) + 1);
    return json({ count: counts.get(key) });
  }
  if (pathname === '/api/reset') return counts.clear(), json({});
  if (pathname === '/api/users') return json([{ id: 1, name: 'Ada' }, { id: 2, name: 'Alan' }]);
  if (pathname === '/api/open') return json({ open: true }, 200, { 'access-control-allow-origin': '*' });
  if (pathname === '/text') return send(200, 'text/plain', 'only text');
  if (pathname === '/redirect') return send(302, 'text/plain', '', { location: query.get('to') });
  if (pathname === '/set-cookie') return send(200, 'text/html', '<p>set</p>', { 'set-cookie': query.getAll('cookie') });
  if (pathname === '/whoami') {
    const user = /user=(\w+)/.exec(request.headers.cookie ?? '')?.[1];
    return page(user ? `<h1>Hello ${user}</h1>` : '<h1>Please sign in</h1>');
  }
  if (pathname === '/strict') {
    return send(200, 'text/html', '<p id="strict">strict</p><script>document.title = "ran"</script>', {
      'x-frame-options': 'DENY',
      'content-security-policy': "default-src 'self'; script-src 'unsafe-inline'; frame-ancestors 'none'",
    });
  }
  if (pathname === '/file.txt') return send(200, 'text/plain', 'a file', { 'content-disposition': 'attachment; filename="file.txt"' });
  json({ missing: pathname }, 404);
}

/** The same application in two places, so that one is another origin. */
export async function serve(ports) {
  const servers = ports.map((port) => createServer((request, response) => void answer(request, response)).listen(port));
  return () => servers.forEach((server) => (server.closeAllConnections(), server.close()));
}
