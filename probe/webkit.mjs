// What a WebKit driver can do, with a time limit on every call.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, readdirSync } from 'node:fs';

const [kind, wantsBidi] = process.argv.slice(2);
setTimeout(() => { console.log('OUT OF TIME'); process.exit(1); }, 75_000);
const show = (name, value) => console.log(`## ${name}:`, typeof value === 'string' ? value : JSON.stringify(value)?.slice(0, 1500));
const pages = {
  '/a': '<title>a</title><style>body{margin:0}</style><button id=b style="width:100px;height:40px" onclick="this.textContent=event.isTrusted+` `+event.detail">b</button><input id=i><a href=/b target=_blank id=l>go</a><iframe id=f src=/f></iframe>',
  '/b': '<title>b</title><h1>B</h1>', '/f': '<p>frame</p>',
};
const server = createServer((q, r) => { r.setHeader('content-type', 'text/html'); r.end(pages[q.url] ?? 'none'); }).listen(0);
await new Promise((d) => server.once('listening', d));
const base = `http://localhost:${server.address().port}`;
const [port, bidiPort] = [4821, 4822];
const program = kind === 'safari' ? 'safaridriver' : 'WebKitWebDriver';
const flags = kind === 'safari' ? ['-p', port, ...(wantsBidi ? ['-b', bidiPort] : [])] : [`--port=${port}`, ...(wantsBidi ? [`--bidi-port=${bidiPort}`] : [])];
const driver = spawn(program, flags.map(String), { stdio: 'inherit' });
driver.on('exit', (code) => show('driver ended', String(code)));
await new Promise((d) => setTimeout(d, 1500));

const ask = async (method, path, body) => {
  const t = performance.now();
  try {
    const answer = await fetch(`http://localhost:${port}${path}`, { method, body: body && JSON.stringify(body), signal: AbortSignal.timeout(20_000) });
    const { value } = await answer.json();
    return { ms: +(performance.now() - t).toFixed(1), ...(value?.error ? { error: `${value.error}: ${value.message}` } : { value }) };
  } catch (error) { return { ms: +(performance.now() - t).toFixed(1), error: String(error.cause ?? error) }; }
};
const mini = kind === 'gtk' && ['x86_64-linux-gnu', 'aarch64-linux-gnu'].flatMap((a) => ['4.1', '4.0', '6.0'].map((v) => `/usr/lib/${a}/webkit${v === '6.0' ? '' : '2'}gtk-${v}/MiniBrowser`)).find(existsSync);
const wanted = kind === 'safari' ? { browserName: 'Safari' } : { 'webkitgtk:browserOptions': { binary: mini, args: ['--automation'] } };
const capabilities = { alwaysMatch: { ...wanted, ...(wantsBidi && { webSocketUrl: true }) } };
show('capabilities asked', capabilities);
const opened = await ask('POST', '/session', { capabilities });
show('session', opened);
if (!opened.value) { driver.kill(); process.exit(1); }
const s = `/session/${opened.value.sessionId}`;
const script = async (text, ...args) => ask('POST', `${s}/execute/sync`, { script: text, args });
if (!wantsBidi) {
  const second = await ask('POST', '/session', { capabilities });
  show('a second session at once', second.error ?? { ms: second.ms, id: second.value.sessionId });
  if (second.value) await ask('DELETE', `/session/${second.value.sessionId}`);
  show('goto', await ask('POST', `${s}/url`, { url: `${base}/a` }));
  show('goto again', await ask('POST', `${s}/url`, { url: `${base}/a` }));
  show('script', await script('return [document.title, document.visibilityState, document.hasFocus(), navigator.userAgent, navigator.webdriver]'));
  for (let i = 0; i < 3; i++) show('small script', (await script('return 1')).ms);
  show('size', await ask('POST', `${s}/window/rect`, { width: 1280, height: 800 }));
  show('inner size', await script('return [innerWidth, innerHeight, devicePixelRatio]'));
  const { value: [left, top] } = await script('const r = b.getBoundingClientRect(); return [r.x, r.y]');
  const click = { actions: [{ type: 'pointer', id: 'm', parameters: { pointerType: 'mouse' }, actions: [{ type: 'pointerMove', x: Math.round(left) + 50, y: Math.round(top) + 20 }, { type: 'pointerDown', button: 0 }, { type: 'pointerUp', button: 0 }] }] };
  for (let i = 0; i < 3; i++) show('click', await ask('POST', `${s}/actions`, click));
  show('clicked', await script('const r = b.getBoundingClientRect(); return [b.textContent, r.x, r.y, r.width, r.height]'));
  await script('i.focus()');
  show('keys', await ask('POST', `${s}/actions`, { actions: [{ type: 'key', id: 'k', actions: [...'hello'].flatMap((value) => [{ type: 'keyDown', value }, { type: 'keyUp', value }]) }] }));
  show('typed', await script('return i.value'));
  show('screenshot', await ask('GET', `${s}/screenshot`).then((r) => ({ ...r, value: r.value?.length })));
  show('new window', await ask('POST', `${s}/window/new`, { type: 'window' }));
  show('windows', await ask('GET', `${s}/window/handles`));
  show('cookie', [await ask('POST', `${s}/cookie`, { cookie: { name: 'a', value: 'b' } }), await ask('GET', `${s}/cookie`)]);
  await script('setTimeout(() => window.said = confirm("sure?"))'); await new Promise((d) => setTimeout(d, 300));
  show('dialog', [await ask('GET', `${s}/alert/text`), await ask('POST', `${s}/alert/accept`, {})]);
  const again = performance.now(); await ask('DELETE', s);
  const next = await ask('POST', '/session', { capabilities }); show('end and start again ms', [+(performance.now() - again).toFixed(0), next.error]);
  if (next.value) { show('cookies left', await ask('POST', `/session/${next.value.sessionId}/url`, { url: `${base}/a` }).then(() => ask('GET', `/session/${next.value.sessionId}/cookie`))); await ask('DELETE', `/session/${next.value.sessionId}`); }
} else {
  show('bidi address', String(opened.value.capabilities.webSocketUrl));
  let ws;
  for (const host of ['localhost', '127.0.0.1', '[::1]']) for (const path of [`/session/${opened.value.sessionId}`, '/session', `/${opened.value.sessionId}`, '/']) {
    if (ws) continue;
    const tried = new WebSocket(`ws://${host}:${bidiPort}${path}`);
    const is = await new Promise((d) => { tried.onopen = () => d('open'); tried.onerror = (e) => d(`refused ${e.message ?? ''}`); setTimeout(d, 2000, 'silent'); });
    show(`socket ${host}${path.replace(opened.value.sessionId, 'ID')}`, is);
    if (is === 'open') ws = tried;
  }
  if (ws) {
    let id = 0; const waiting = new Map(); const seen = new Map();
    ws.onmessage = ({ data }) => { const m = JSON.parse(data); if (m.id === undefined) return seen.set(m.method, (seen.get(m.method) ?? 0) + 1); waiting.get(m.id)?.(m); };
    const send = (method, params = {}) => new Promise((d) => { const t = performance.now(); setTimeout(() => d({ error: 'NO ANSWER' }), 4000); waiting.set(++id, (m) => d({ ms: +(performance.now() - t).toFixed(1), ...(m.error ? { error: `${m.error}: ${m.message}` } : { result: m.result }) })); ws.send(JSON.stringify({ id, method, params })); });
    const attempt = async (method, params) => { const r = await send(method, params); show(method, r); return r.result; };
    for (const event of ['browsingContext', 'network', 'script', 'log', 'input']) await attempt('session.subscribe', { events: [event] });
    const tree = await attempt('browsingContext.getTree', {});
    const context = tree?.contexts[0]?.context;
    const user = await attempt('browser.createUserContext', {});
    if (user) await attempt('browsingContext.create', { type: 'window', userContext: user.userContext });
    await attempt('browsingContext.create', { type: 'tab' });
    await attempt('script.addPreloadScript', { functionDeclaration: '() => { window.early = 1 }' });
    await attempt('script.addPreloadScript', { functionDeclaration: '() => { window.early = 1 }', sandbox: 'ours' });
    await attempt('network.addIntercept', { phases: ['beforeRequestSent'], urlPatterns: [{ type: 'string', pattern: `${base}/none` }] });
    await attempt('network.addDataCollector', { dataTypes: ['response'], maxEncodedDataSize: 1e6 });
    await attempt('browsingContext.navigate', { context, url: `${base}/a`, wait: 'complete' });
    const target = { context };
    await attempt('script.callFunction', { functionDeclaration: '() => document.title + window.early', awaitPromise: true, target });
    await attempt('script.callFunction', { functionDeclaration: '() => document.title', awaitPromise: true, target: { context, sandbox: 'ours' } });
    await attempt('browsingContext.setViewport', { context, viewport: { width: 800, height: 600 } });
    await attempt('input.performActions', { context, actions: [{ type: 'pointer', id: 'm', actions: [{ type: 'pointerMove', x: 50, y: 20 }, { type: 'pointerDown', button: 0 }, { type: 'pointerUp', button: 0 }] }] });
    await attempt('browsingContext.captureScreenshot', { context }).then(() => {});
    await attempt('storage.getCookies', {});
    await attempt('emulation.setLocaleOverride', { locale: 'de-DE', contexts: [context] });
    await attempt('emulation.setTimezoneOverride', { timezone: 'Asia/Tokyo', contexts: [context] });
    await attempt('permissions.setPermission', { descriptor: { name: 'geolocation' }, state: 'granted', origin: base });
    show('events seen', [...seen]);
  }
}
driver.kill(); process.exit(0);
