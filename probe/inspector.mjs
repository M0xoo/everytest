// What WebKitGTK's own remote inspector offers to whoever starts the page.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
setTimeout(() => { console.log('OUT OF TIME'); process.exit(1); }, 70_000);
const show = (name, value) => console.log(`## ${name}:`, typeof value === 'string' ? value : JSON.stringify(value)?.slice(0, 1200));
let asked = 0; let last = {};
const server = createServer((q, r) => { asked++; last = q.headers; r.setHeader('content-type', 'text/html'); r.end('<title>a</title><body style="margin:0"><button id=b style="width:100px;height:40px" onclick="this.textContent=event.isTrusted">b</button><script>window.theirs = 1</script>'); }).listen(0);
await new Promise((d) => server.once('listening', d));
const base = `http://localhost:${server.address().port}`;
const browser = '/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/MiniBrowser';
const [program, args] = process.argv[2] === 'stock' ? [browser, ['--enable-developer-extras=true', base]] : ['/usr/bin/python3', ['probe/host.py', base]];
const child = spawn(program, args, { stdio: 'inherit', env: { ...process.env, WEBKIT_INSPECTOR_HTTP_SERVER: '127.0.0.1:4830' } });
let html;
for (let i = 0; i < 100 && !/socket.\d/.test(html); i++) { await new Promise((d) => setTimeout(d, 300)); html = await fetch('http://127.0.0.1:4830/', { signal: AbortSignal.timeout(2000) }).then((r) => r.text(), () => undefined); }
show('page of the inspector', String(html).slice(0, 2500));
await new Promise((d) => setTimeout(d, 5000));
const path = /socket\/\d+\/\d+\/\w+/.exec(html ?? '')?.[0];
show('socket', String(path));
if (path) {
  const ws = new WebSocket(`ws://127.0.0.1:4830/${path}`);
  await new Promise((d, e) => { ws.onopen = d; ws.onerror = () => e(new Error('no socket')); });
  let target; let id = 0; const waiting = new Map();
  const said = new Map();
  const hear = (m) => { if (m.method) said.set(m.method, m.params); if (m.method === 'Target.targetCreated') { target ??= m.params.targetInfo.targetId; show('target', m.params); } if (m.method === 'Target.dispatchMessageFromTarget') return hear(JSON.parse(m.params.message)); if (m.id) waiting.get(m.id)?.(m); };
  ws.onmessage = ({ data }) => hear(JSON.parse(data));
  await new Promise((d) => setTimeout(d, 1000));
  const send = (method, params = {}) => new Promise((d) => { const inner = ++id; setTimeout(() => d({ error: 'NO ANSWER' }), 2000); waiting.set(inner, d); ws.send(JSON.stringify({ id: ++id, method: 'Target.sendMessageToTarget', params: { targetId: target, message: JSON.stringify({ id: inner, method, params }) } })); });
  const ask = async (expression) => { const a = await send('Runtime.evaluate', { expression, returnByValue: true }); return a.result?.result?.value ?? a; };
  const until = async (name, ms = 3000) => { for (let i = 0; i < ms / 20 && !said.has(name); i++) await new Promise((d) => setTimeout(d, 20)); return said.get(name); };
  const visit = async (path, ms = 700) => { said.clear(); await ask(`void (location.href = ${JSON.stringify(path)})`); await new Promise((d) => setTimeout(d, ms)); };
  for (const domain of ['Page', 'Runtime', 'Network', 'Console']) await send(`${domain}.enable`);
  await send('Page.setBootstrapScript', { source: 'window.early = typeof window.theirs + document.scripts.length' });
  await visit('/b');
  show('early script', await ask('window.early'));
  show('events of a visit', [...said.keys()]);
  show('script by an address with a fresh world', await send('Page.createUserWorld', { name: 'ours' }));
  await send('Page.overrideUserPreference', { name: 'PrefersColorScheme', value: 'Dark' });
  await send('Page.overrideUserPreference', { name: 'PrefersReducedMotion', value: 'Reduce' });
  await send('Page.setEmulatedMedia', { media: 'print' });
  show('dark, reduced, print', await ask(`['(prefers-color-scheme: dark)', '(prefers-reduced-motion: reduce)', 'print'].map((m) => matchMedia(m).matches).join()`));
  await send('Page.setEmulatedMedia', { media: '' });
  await send('Page.overrideUserAgent', { value: 'us' });
  await visit('/c');
  show('user agent', await ask('navigator.userAgent'));
  show('interception on', [await send('Network.setInterceptionEnabled', { enabled: true }), await send('Network.addInterception', { url: '.*', stage: 'request', isRegex: true })]);
  let before = asked;
  await visit('/made-up');
  let held = await until('Network.requestIntercepted');
  show('held', held ?? [...said.keys()]);
  if (held) {
    show('answered', await send('Network.interceptRequestWithResponse', { requestId: held.requestId, content: '<title>ours</title><p>made</p>', base64Encoded: false, mimeType: 'text/html', status: 200, statusText: 'OK', headers: { a: 'b' } }));
    await new Promise((d) => setTimeout(d, 700));
    show('title of what we made', await ask('document.title + location.pathname'));
    show('the server was asked', asked - before);
  }
  for (const [name, method, more] of [['sent on', 'Network.interceptContinue', { stage: 'request' }], ['changed', 'Network.interceptWithRequest', { headers: { 'x-ours': 'yes' } }], ['refused', 'Network.interceptRequestWithError', { errorType: 'AccessControl' }]]) {
    said.clear(); before = asked;
    await ask(`void fetch('/api').then((r) => r.text()).then((t) => (window.got = t.slice(0, 12)), (e) => (window.got = String(e)))`);
    held = await until('Network.requestIntercepted');
    show(`${name}: held`, Boolean(held));
    if (!held) continue;
    show(name, await send(method, { requestId: held.requestId, ...more }));
    await new Promise((d) => setTimeout(d, 500));
    show(`${name}: page got`, [await ask('window.got'), asked - before, last['x-ours']]);
  }
  await send('Network.setInterceptionEnabled', { enabled: false });
  await send('Page.overrideSetting', { setting: 'ScriptEnabled', value: false });
  await visit('/d');
  show('no scripts: theirs, ours', await ask('typeof window.theirs + document.title'));
  const pictured = performance.now(); let size;
  for (let i = 0; i < 10; i++) size = (await send('Page.snapshotRect', { x: 0, y: 0, width: 1280, height: 720, coordinateSystem: 'Viewport' })).result?.dataURL.length;
  show('ten pictures ms, size', [performance.now() - pictured, size]);
  const told = performance.now(); for (let i = 0; i < 200; i++) await send('Runtime.evaluate', { expression: '1', returnByValue: true });
  show('one evaluate ms', (performance.now() - told) / 200);
}
child.kill(); process.exit(0);
