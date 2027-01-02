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
  '/network': page(`<button id="go" onclick="fetch('/api/echo?from=page', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ a: 1 }) }).then((r) => r.text()).then((t) => { out.textContent = t })">Go</button>
    <button id="ask" onclick="out.textContent = String(confirm('Sure?')) + prompt('Name?', 'Ada')">Ask</button><button id="log" onclick="console.warn('careful', 3, true); setTimeout(() => { throw new TypeError('broken page') })">Log</button>
    <button id="other" onclick="fetch('http://localhost:4197/api/echo', { method: 'PUT', headers: { 'x-extra': '1' }, body: 'hi' }).then((r) => r.text(), (e) => 'refused').then((t) => { out.textContent = t })">Other</button>
    <button id="moved" onclick="fetch('/api/moved?status=302').then((r) => r.text()).then(() => { out.textContent = 'moved' })">Moved</button><p id="out"></p>`),
  '/files': page(`<label>One <input type="file" id="one"></label><input type="file" id="many" multiple><button onclick="many.click()">Choose</button><p id="out"></p>
    <script>for (const input of [one, many]) for (const name of ['input', 'change']) input.addEventListener(name, async () => {
      const entry = out.appendChild(document.createElement('span'));
      const files = await Promise.all([...input.files].map(async (file) => [file.name, file.type, await file.text()].join(':')));
      entry.textContent = name + ' ' + files.join(',') + ';';
    })</script>`),
  '/input': page(`<style>body { margin: 0 } #pad { width: 300px; height: 100px; background: #eee } .item { width: 80px; height: 30px; background: #ccc; margin: 5px }</style>
    <div id="pad"></div><input id="text"><div id="veiled" style="position:relative"><button id="under">Under</button><div style="position:absolute;inset:0"></div></div>
    <div class="item" id="card" draggable="true">Card</div><div class="item" id="fixed" draggable="true">Fixed</div><div class="item" id="bin">Bin</div>
    <pre id="log"></pre><div style="height:3000px"></div><button id="deep">Deep</button>
    <script>
      const say = (text) => (log.textContent += text + '\\n');
      for (const name of ['mousedown', 'mousemove', 'mouseup', 'click', 'dblclick', 'contextmenu', 'wheel'])
        pad.addEventListener(name, (e) => { say([name, e.clientX, e.clientY, 'b' + e.button, 'B' + e.buttons, 'n' + (name === 'wheel' ? e.deltaY : e.detail), e.shiftKey ? 'shift' : ''].join(' ')); });
      for (const name of ['keydown', 'keypress', 'keyup', 'input'])
        text.addEventListener(name, (e) => say([name, e.key, e.code, e.repeat, e.shiftKey, e.ctrlKey, e.data].join(' ')));
      for (const name of ['dragstart', 'dragenter', 'dragover', 'dragleave', 'drop', 'dragend', 'mousedown', 'mouseup'])
        for (const element of [card, fixed, bin]) element.addEventListener(name, (e) => {
          if (name === 'dragstart') { if (element === fixed) return e.preventDefault(); e.dataTransfer.setData('text/plain', 'card'); }
          if (name === 'dragover' || name === 'drop') e.preventDefault();
          if (name !== 'dragover') say([element.id, name, name === 'drop' ? e.dataTransfer.getData('text/plain') : ''].join(' '));
        });
      under.onclick = () => say('under'); deep.onclick = () => say('deep');
      under.addEventListener('custom', (e) => say('custom ' + e.bubbles + ' ' + e.detail));
      under.addEventListener('keydown', (e) => say('sent ' + e.key));
    </script>`),
  '/frames': page(`<iframe title="Form" name="form" src="http://localhost:4197/form"></iframe><iframe srcdoc="<b>inner</b>"></iframe>
    <div id="outside" style="padding-top: 900px"><iframe title="Outer" srcdoc="<iframe srcdoc='<i>innermost</i>'></iframe>"></iframe></div>
    <iframe title="Sandboxed" sandbox="allow-scripts" srcdoc="<p>alone</p>"></iframe>`),
  '/hanging': page('<h1>Hanging</h1><img src="/api/slow">'),
  '/cookie': page('<p id="seen"></p><script>seen.textContent = document.cookie || "none"; document.cookie = "visited=yes"</script>'),
};
/** How often what has a name is still cut off before it is answered. */
const cuts = new Map();
const api = async (request, response, url) => {
  const chunks = [];
  for await (const chunk of request) chunks.push(chunk);
  const answer = (status, headers, body = '') => response.writeHead(status, headers).end(body);
  const { 'content-type': type = null, authorization = null, cookie = null, 'x-extra': extra = null } = request.headers;
  switch (url.pathname) {
    case '/api/cut': {
      const name = url.searchParams.get('name');
      const left = cuts.get(name) ?? Number(url.searchParams.get('times'));
      cuts.set(name, left - 1);
      if (left > 0) return request.socket.destroy();
    } // falls through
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
    case '/api/referer': return answer(200, { 'content-type': 'text/html' }, request.headers.referer ?? 'none');
    case '/api/broken': return answer(500, {}, 'the database is on fire');
    case '/api/slow': return undefined;
    case '/api/late': return setTimeout(answer, 700, 200, {}, 'late');
    case '/api/events': return response.writeHead(200, { 'content-type': 'text/event-stream' }).write('data: x\n\n');
    case '/api/passes.js': {
      const script = `oninstall = () => skipWaiting(); onactivate = (event) => event.waitUntil(clients.claim()); onfetch = (event) => event.respondWith(fetch(event.request));`;
      return answer(200, { 'content-type': 'text/javascript', 'service-worker-allowed': '/' }, script);
    }
    case '/api/service.js': return answer(200, { 'content-type': 'text/javascript', 'service-worker-allowed': '/' }, '/* nothing */');
    default: return answer(404, {});
  }
};
createServer((request, response) => {
  const url = new URL(request.url, 'http://127.0.0.1:4197');
  if (url.pathname.startsWith('/api/')) return api(request, response, url);
  const body = PAGES[request.url];
  response.writeHead(body ? 200 : 404, { 'content-type': 'text/html' }).end(body ?? page('Not found'));
}).listen(4197, '127.0.0.1');
