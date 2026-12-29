// What WebKitGTK's own remote inspector offers to whoever starts the page.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
setTimeout(() => { console.log('OUT OF TIME'); process.exit(1); }, 70_000);
const show = (name, value) => console.log(`## ${name}:`, typeof value === 'string' ? value : JSON.stringify(value)?.slice(0, 1200));
let asked = 0;
const server = createServer((q, r) => { asked++; r.setHeader('content-type', 'text/html'); r.end('<title>a</title><body style="margin:0"><button id=b style="width:100px;height:40px" onclick="this.textContent=event.isTrusted">b</button><script>window.theirs = 1</script>'); }).listen(0);
await new Promise((d) => server.once('listening', d));
const base = `http://localhost:${server.address().port}`;
const browser = '/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/MiniBrowser';
const [program, args] = process.argv[2] === 'stock' ? [browser, ['--enable-developer-extras=true', base]] : ['/usr/bin/python3', ['probe/host.py', base]];
const child = spawn(program, args, { stdio: 'inherit', env: { ...process.env, WEBKIT_INSPECTOR_HTTP_SERVER: '127.0.0.1:4830' } });
let html;
for (let i = 0; i < 100 && !/socket.\d/.test(html); i++) { await new Promise((d) => setTimeout(d, 300)); html = await fetch('http://127.0.0.1:4830/', { signal: AbortSignal.timeout(2000) }).then((r) => r.text(), () => undefined); }
show('page of the inspector', String(html).slice(0, 2500));
await new Promise((d) => setTimeout(d, 1500));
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
  for (const [method, params] of [
    ['Page.enable'], ['Runtime.enable'], ['Network.enable'], ['Console.enable'], ['Runtime.evaluate', { expression: 'navigator.userAgent', returnByValue: true }],
    ['Page.getResourceTree'], ['Page.setBootstrapScript', { source: 'window.early = 1' }], ['Page.navigate', { url: 'data:text/html,<p>x</p>' }],
    ['Network.setInterceptionEnabled', { enabled: true }], ['Network.addInterception', { url: 'http', stage: 'request', isRegex: true }],
    ['Network.setEmulatedConditions', { bytesPerSecondLimit: 1000 }], ['Page.overrideUserAgent', { value: 'us' }], ['Page.overrideSetting', { setting: 'ScriptEnabled', value: false }],
    ['Page.overrideUserPreference', { name: 'PrefersColorScheme', value: 'Dark' }], ['Page.setEmulatedMedia', { media: 'print' }], ['Page.getCookies'],
    ['Page.setScreenSizeOverride', { width: 400, height: 300 }], ['Page.snapshotRect', { x: 0, y: 0, width: 50, height: 50, coordinateSystem: 'Viewport' }], ['Input.dispatchMouseEvent', {}],
  ]) show(method, await send(method, params));
  // A request answered by us, and one sent on with other headers.
  await send('Page.overrideSetting', { setting: 'ScriptEnabled' });
  said.clear(); const before = asked;
  void send('Page.navigate', { url: `${base}/made-up` });
  await new Promise((d) => setTimeout(d, 800));
  const held = said.get('Network.requestIntercepted');
  show('held', held ?? [...said.keys()]);
  if (held) show('answered', await send('Network.interceptRequestWithResponse', { requestId: held.requestId, content: '<title>ours</title>', base64Encoded: false, mimeType: 'text/html', status: 200, statusText: 'OK', headers: { a: 'b' } }));
  await new Promise((d) => setTimeout(d, 500));
  show('title now', await send('Runtime.evaluate', { expression: 'document.title', returnByValue: true }));
  show('asked the server', asked - before);
}
child.kill(); process.exit(0);
