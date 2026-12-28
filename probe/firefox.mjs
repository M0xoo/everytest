import { spawn } from 'node:child_process';
import { mkdtempSync, writeFileSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

setTimeout(() => { console.log('OUT OF TIME'); process.exit(1); }, 80_000);
const now = () => performance.now();
const show = (name, value) => console.log(`## ${name}:`, typeof value === 'string' ? value : JSON.stringify(value));
const pages = {
  '/a': '<title>a</title><h1>A</h1><input id=i><a href=/b id=l>go</a><button id=b onclick="this.textContent=event.isTrusted+` `+event.detail">b</button><iframe src=/f></iframe><script>window.order=[typeof __everytest]</script>',
  '/b': '<title>b</title><h1>B</h1>', '/f': '<p>frame</p>',
};
const server = createServer((q, r) => {
  if (q.url === '/slow') return setTimeout(() => r.end('slow'), 500);
  if (q.url === '/echo') { let body = ''; q.on('data', (d) => (body += d)); return q.on('end', () => r.setHeader('x-a', 'b').end(JSON.stringify({ headers: q.headers, body }))); }
  r.setHeader('content-type', 'text/html').end(pages[q.url] ?? '');
}).listen(0);
await new Promise((d) => server.once('listening', d));
const base = `http://localhost:${server.address().port}`;

const profile = mkdtempSync(join(tmpdir(), 'ff-'));
writeFileSync(join(profile, 'user.js'), [
  ['browser.shell.checkDefaultBrowser', false], ['browser.startup.page', 0], ['browser.startup.homepage', 'about:blank'], ['browser.startup.homepage_override.mstone', 'ignore'],
  ['datareporting.policy.dataSubmissionEnabled', false], ['toolkit.telemetry.enabled', false], ['app.update.disabledForTesting', true], ['focusmanager.testmode', true],
  ['browser.newtabpage.enabled', false], ['dom.ipc.processPrelaunch.enabled', true],
].map(([k, v]) => `user_pref(${JSON.stringify(k)}, ${JSON.stringify(v)});`).join('\n'));
let t = now();
const child = spawn('firefox', ['--headless', '--no-remote', '--profile', profile, '--remote-debugging-port=0', '--remote-allow-system-access'], { stdio: ['ignore', 'ignore', 'pipe'], env: { ...process.env, MOZ_REMOTE_ALLOW_SYSTEM_ACCESS: '1' } });
const url = await new Promise((done) => { let said = ''; child.stderr.on('data', (d) => { said += d; const m = /listening on (ws:\S+)/.exec(said); if (m) done(m[1]); }); });
show('launched ms', now() - t);
const ws = new WebSocket(`${url}/session`);
await new Promise((d, e) => { ws.onopen = d; ws.onerror = e; });
let id = 0; const waiting = new Map(); const events = [];
ws.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  if (m.type === 'event') return events.push({ at: now(), ...m });
  waiting.get(m.id)?.(m);
};
const raw = (method, params = {}) => new Promise((done) => { setTimeout(() => done({ type: 'error', error: 'NO ANSWER', message: method }), method === 'session.new' ? 40_000 : 3000); waiting.set(++id, done); ws.send(JSON.stringify({ id, method, params })); });
const send = async (method, params) => { const m = await raw(method, params); if (m.type === 'error') throw new Error(`${method}: ${m.error}: ${m.message}`); return m.result; };
const timed = async (name, work) => { const t = now(); const r = await work(); show(`${name} ms`, +(now() - t).toFixed(1)); return r; };
const attempt = async (name, work) => { try { show(name, await work()); } catch (e) { show(`${name} FAILED`, e.message); } };

const session = await timed('session.new', () => send('session.new', { capabilities: { alwaysMatch: { acceptInsecureCerts: true, unhandledPromptBehavior: { default: 'ignore' } } } }));
show('capabilities', session.capabilities);
await timed('subscribe', () => send('session.subscribe', { events: ['browsingContext', 'script', 'log', 'input'] }));
const injected = readFileSync('plugins/chromium/src/injected.js', 'utf8');
await timed('preload', () => send('script.addPreloadScript', { functionDeclaration: `() => { ${injected} }`, sandbox: 'everytest' }));
const call = (context, functionDeclaration, args = [], sandbox) => raw('script.callFunction', { functionDeclaration, awaitPromise: true, target: { context, ...(sandbox && { sandbox }) }, arguments: args.map((value) => typeof value === 'object' ? value : { type: typeof value, value }), userActivation: true });
const value = (m) => m.type === 'error' ? `${m.error}: ${m.message}` : m.result.type === 'exception' ? `THROWN ${m.result.exceptionDetails.text}` : m.result.result.value ?? m.result.result;

show('tree', await send('browsingContext.getTree', {}));
for (const [type, background] of [['tab', false], ['tab', false], ['tab', true], ['tab', true], ['window', false], ['window', false], ['window', true]]) {
  const { userContext } = await send('browser.createUserContext');
  const { context } = await timed(`create ${type} background=${background}`, () => send('browsingContext.create', { type, background, userContext }));
  await timed('  viewport', () => send('browsingContext.setViewport', { context, viewport: { width: 1280, height: 720 } }));
  await timed('  goto', () => send('browsingContext.navigate', { context, url: `${base}/a`, wait: 'complete' }));
  show('  state', value(await call(context, `async () => JSON.stringify([document.visibilityState, document.hasFocus(), innerWidth, innerHeight, order, typeof __everytest, await Promise.race([new Promise(d => requestAnimationFrame(() => d('raf'))), new Promise(d => setTimeout(d, 1000, 'no raf'))])])`)));
  await timed('  remove', () => send('browser.removeUserContext', { userContext }));
}
const { userContext } = await send('browser.createUserContext');
const one = (await send('browsingContext.create', { type: 'tab', userContext })).context;
const two = (await send('browsingContext.create', { type: 'window', userContext })).context;
const state = `async () => JSON.stringify([document.visibilityState, document.hasFocus(), await Promise.race([new Promise(d => requestAnimationFrame(() => d('raf'))), new Promise(d => setTimeout(d, 1500, 'no raf'))])])`;
show('tab beside window', [value(await call(one, state)), value(await call(two, state))]);
await send('browsingContext.activate', { context: one });
show('after activate of the tab', [value(await call(one, state)), value(await call(two, state))]);
const three = (await send('browsingContext.create', { type: 'tab', userContext })).context;
show('tab in front of tab', [value(await call(one, state)), value(await call(three, state))]);

events.length = 0;
t = now();
await send('browsingContext.navigate', { context: one, url: `${base}/a`, wait: 'complete' });
show('events of goto', events.map((e) => [+(e.at - t).toFixed(1), e.method, e.params.sandbox ?? '', e.params.url ?? e.params.origin ?? '', e.params.context === one, e.params.type ?? '']));
show('in the sandbox', value(await call(one, '() => typeof __everytest', [], 'everytest')));
const run = `async (name, argument, timeout) => JSON.stringify(await __everytest.run(name, JSON.parse(argument), timeout))`;
const css = (v) => [{ kind: 'css', value: v }];
for (const [name, argument] of [['title', null], ['aim', { target: css('#b'), enabled: true, press: true }], ['find', { target: css('#b') }], ['look', {}], ['idle', null], ['drawn', null], ['extent', null], ['expect', { target: css('h1'), matcher: 'toHaveText', expected: 'A' }]]) {
  await timed(`run ${name}`, async () => show(`run ${name}`, String(value(await call(one, run, [name, JSON.stringify(argument), 2000], 'everytest'))).slice(0, 300)));
}
await call(one, run, ['find', JSON.stringify({ target: css('#b') }), 2000], 'everytest');
const node = await call(one, '() => __everytest.found[0]', [], 'everytest');
show('node', node);
show('node in page', value(await call(one, '(e) => e.id + e.outerHTML', [{ sharedId: node.result.result.sharedId }])));
show('iframe window', await call(one, '() => document.querySelector("iframe").contentWindow', [], 'everytest'));

const aim = JSON.parse(value(await call(one, run, ['aim', JSON.stringify({ target: css('#b'), enabled: true, press: true }), 2000], 'everytest')));
const { x, y } = aim.ok;
const click = (context, x, y) => send('input.performActions', { context, actions: [{ type: 'pointer', id: 'mouse', actions: [{ type: 'pointerMove', x: Math.floor(x), y: Math.floor(y) }, { type: 'pointerDown', button: 0 }, { type: 'pointerUp', button: 0 }] }] });
for (let i = 0; i < 4; i++) await timed('click', () => click(one, x, y));
show('clicked', value(await call(one, '() => document.querySelector("#b").textContent')));
show('landed', value(await call(one, run, ['landed', '{}', 100], 'everytest')));
await call(one, '() => document.querySelector("#i").focus()');
await timed('keys', () => send('input.performActions', { context: one, actions: [{ type: 'key', id: 'k', actions: [...'hello'].flatMap((value) => [{ type: 'keyDown', value }, { type: 'keyUp', value }]) }] }));
show('typed', value(await call(one, '() => document.querySelector("#i").value + document.hasFocus()')));
await attempt('fractional move', () => send('input.performActions', { context: one, actions: [{ type: 'pointer', id: 'mouse', actions: [{ type: 'pointerMove', x: 10.5, y: 10.25 }] }] }));

if (0) await 0;
const gone = call(one, '() => new Promise(() => {})', [], 'everytest');
const long = call(one, '() => new Promise(() => {})');
await send('browsingContext.navigate', { context: one, url: `${base}/b`, wait: 'none' });
t = now();
show('gone in sandbox', value(await gone)); show('gone in page', value(await long)); show('gone after ms', now() - t);
let races = {};
for (let i = 0; i < 30; i++) {
  void raw('browsingContext.navigate', { context: one, url: `${base}/${i % 2 ? 'a' : 'b'}`, wait: 'none' });
  for (let j = 0; j < 4; j++) { const said = String(value(await call(one, '() => typeof __everytest + document.readyState + location.pathname', [], 'everytest'))); races[said] = (races[said] ?? 0) + 1; }
}
show('races', races);

const { contexts: chrome } = await send('browsingContext.getTree', { 'moz:scope': 'chrome' });
show('chrome', chrome.map(({ context, url, 'moz:name': name }) => ({ context, url, name })));
await attempt('chrome call', async () => value(await call(chrome[0].context, `() => JSON.stringify([typeof Services, typeof gBrowser, gBrowser.browsers.length, gBrowser.selectedBrowser.browsingContext.id, Object.getOwnPropertyNames(BrowsingContext.prototype).concat(Object.getOwnPropertyNames(CanonicalBrowsingContext.prototype))])`)));
await attempt('force active', async () => value(await call(chrome[0].context, `() => JSON.stringify(gBrowser.browsers.map((b) => { b.browsingContext.isActive = true; return [b.browsingContext.isActive, b.docShellIsActive]; }))`)));
show('all active?', [value(await call(one, state)), value(await call(three, state))]);

await send('session.subscribe', { events: ['network'] });
const { collector } = await send('network.addDataCollector', { dataTypes: ['request', 'response'], maxEncodedDataSize: 1e7 });
events.length = 0;
await call(one, `() => { console.log('hi', { a: 1 }, [1, 2], document.body); console.error('bad'); setTimeout(() => { throw new TypeError('oops'); }); return fetch('/echo', { method: 'POST', body: 'x=1' }).then((r) => r.text()); }`);
await new Promise((d) => setTimeout(d, 200));
for (const e of events) show(e.method, e.params);
const request = events.find((e) => e.method === 'network.responseCompleted')?.params.request.request;
await attempt('request body', () => send('network.getData', { dataType: 'request', request }));
await attempt('response body', () => send('network.getData', { dataType: 'response', request }));
await timed('screenshot', async () => show('screenshot bytes', (await send('browsingContext.captureScreenshot', { context: one })).data.length));
events.length = 0;
await send('browsingContext.reload', { context: one, wait: 'complete' });
show('reload events', events.map((e) => [e.method, e.params.navigation]));
child.kill(); server.close(); server.closeAllConnections();
setTimeout(() => process.exit(), 500);
