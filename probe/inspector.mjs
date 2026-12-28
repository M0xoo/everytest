// What WebKitGTK's own remote inspector offers to whoever starts the page.
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
setTimeout(() => { console.log('OUT OF TIME'); process.exit(1); }, 40_000);
const show = (name, value) => console.log(`## ${name}:`, typeof value === 'string' ? value : JSON.stringify(value)?.slice(0, 1200));
const mini = ['4.1', '4.0', '6.0'].map((v) => `/usr/lib/x86_64-linux-gnu/webkit${v === '6.0' ? '' : '2'}gtk-${v}/MiniBrowser`).find(existsSync);
const child = spawn(mini, ['about:blank'], { stdio: 'inherit', env: { ...process.env, WEBKIT_INSPECTOR_HTTP_SERVER: '127.0.0.1:4830' } });
child.on('error', (error) => show('no browser', String(error)));
let html;
for (let i = 0; i < 40 && !html?.includes('ws'); i++) { await new Promise((d) => setTimeout(d, 250)); html = await fetch('http://127.0.0.1:4830/').then((r) => r.text(), () => undefined); }
show('page of the inspector', String(html).slice(0, 2500));
const path = /socket\/\d+\/\d+\/\w+/.exec(html ?? '')?.[0];
show('socket', String(path));
if (path) {
  const ws = new WebSocket(`ws://127.0.0.1:4830/${path}`);
  await new Promise((d, e) => { ws.onopen = d; ws.onerror = () => e(new Error('no socket')); });
  let target; let id = 0; const waiting = new Map();
  const hear = (m) => { if (m.method === 'Target.targetCreated') { target ??= m.params.targetInfo.targetId; show('target', m.params); } if (m.method === 'Target.dispatchMessageFromTarget') return hear(JSON.parse(m.params.message)); if (m.id) waiting.get(m.id)?.(m); };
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
}
child.kill(); process.exit(0);
