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


const replace = `(html) => { window.stop(); document.open(); document.write(html); document.close(); return document.readyState; }`;
const brief = () => { for (const { method, params } of events) if (!/^log|^input/.test(method)) show(`   ${method}`, { c: (params.context ?? params.source?.context)?.slice(0, 4), nav: params.navigation?.slice(0, 4), url: params.url, realm: params.realm?.slice(0, 4), sandbox: params.sandbox, origin: params.origin, opener: params.originalOpener?.slice(0, 4) }); events.length = 0; };
const pause = (ms) => new Promise((d) => setTimeout(d, ms));
const fresh = async () => { const { userContext } = await send('browser.createUserContext'); const { context } = await send('browsingContext.create', { type: 'window', background: false, userContext }); return context; };
events.length = 0;
const one = await fresh(); await pause(300); show('fresh window'); brief();
for (const [name, sandbox] of [['page', undefined], ['sandbox', 'everytest']]) for (let i = 0; i < 2; i++) {
  show(`replace ${i} in ${name}`, value(await call(one, replace, ['<p>hi</p><iframe srcdoc="<b>x</b>"></iframe><script>window.ran = 1</script>'], sandbox)));
  await pause(300); brief();
  show('  then', value(await call(one, '() => document.readyState + document.body.innerHTML + window.ran + typeof __everytest', [], sandbox)));
}
await send('browsingContext.navigate', { context: one, url: `${base}/a`, wait: 'complete' }); events.length = 0;
show('replace after goto', value(await call(one, replace, ['<p>hi</p>']))); await pause(300); brief();
for (const url of ['chrome://browser/content/browser.xhtml', 'about:config', 'file:///etc/hostname']) { show(url, await raw('browsingContext.navigate', { context: one, url, wait: 'complete' })); await pause(100); brief(); }

const { contexts: chrome } = await send('browsingContext.getTree', { 'moz:scope': 'chrome' });
const inChrome = (body) => call(chrome[0].context, `async () => { ${body} }`).then(value);
show('overrides', await inChrome(`return JSON.stringify([...Object.getOwnPropertyNames(BrowsingContext.prototype), ...Object.getOwnPropertyNames(CanonicalBrowsingContext.prototype)].filter((name) => /override|allow|touch|csp|emul|print|medium/i.test(name)))`));
show('prefs', await inChrome(`return JSON.stringify(['ui.prefersReducedMotion', 'ui.prefersContrast', 'browser.display.document_color_use', 'layout.css.prefers-contrast.enabled', 'ui.useAccessibilityTheme', 'security.csp.enable'].map((name) => [name, Services.prefs.getPrefType(name)]))`));
const two = await fresh();
await send('browsingContext.navigate', { context: two, url: `${base}/a`, wait: 'complete' });
const seen = `() => JSON.stringify(['(prefers-reduced-motion: reduce)', '(forced-colors: active)', '(prefers-contrast: more)', 'print'].map((q) => matchMedia(q).matches))`;
show('media before', value(await call(two, seen)));
await inChrome(`Services.prefs.setIntPref('ui.prefersReducedMotion', 1); Services.prefs.setIntPref('ui.prefersContrast', 1);`); await pause(300);
show('media with prefs', value(await call(two, seen)));
for (const [name, set] of [['forced', "forcedColorsOverride = 'active'"], ['contrast', "prefersContrastOverride = 'more'"], ['motion', "prefersReducedMotionOverride = 'reduce'"], ['print', "mediumOverride = 'print'"]]) {
  show(name, await inChrome(`for (const w of Services.wm.getEnumerator('navigator:browser')) w.gBrowser.selectedBrowser.browsingContext.${set}; return 'set'`)); await pause(150); show('  media', value(await call(two, seen)));
}
const three = await fresh(); events.length = 0;
show('no scripts', await inChrome(`for (const w of Services.wm.getEnumerator('navigator:browser')) w.gBrowser.selectedBrowser.browsingContext.allowJavascript = false; return 'set'`));
show('  call in page', value(await call(three, '() => 1 + 1')));
show('  call in sandbox', value(await call(three, '() => 1 + 1', [], 'everytest')));
show('  replace in sandbox', value(await call(three, replace, ['<noscript>off</noscript><p>sent</p><script>document.querySelector("p").textContent = "ran"</script>'], 'everytest'))); await pause(300); brief();
await raw('browsingContext.navigate', { context: three, url: `${base}/a`, wait: 'complete' }); await pause(200); brief();
show('  call in page', value(await call(three, '() => document.title + typeof order')));
show('  call in sandbox', value(await call(three, '() => document.title + typeof __everytest', [], 'everytest')));
show('  timer in sandbox', value(await call(three, '() => new Promise((d) => requestAnimationFrame(() => d("drawn")))', [], 'everytest')));
child.kill('SIGKILL'); process.exit(0);
