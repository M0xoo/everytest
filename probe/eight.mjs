// The ten questions that are left before the plugin is written.
import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { createInterface } from 'node:readline';
import { readFileSync } from 'node:fs';
setTimeout(() => { console.log('OUT OF TIME'); process.exit(1); }, 100_000);
const show = (name, value) => console.log(`## ${name}:`, typeof value === 'string' ? value : JSON.stringify(value)?.slice(0, 900));
const sleep = (ms) => new Promise((d) => setTimeout(d, ms));
const PAGE = `<!doctype html><title>t</title><body style="margin:0"><input id=i style="width:200px;height:30px;display:block"><textarea id=a></textarea><div id=e contenteditable>x</div>
<button id=b style="position:absolute;left:300px;top:0;width:100px;height:40px">b</button><iframe id=f></iframe><script>window.theirs = 1; window.heard = [];
for (const n of ['keydown','beforeinput','input','compositionstart','compositionend','focus']) addEventListener(n, (e) => heard.push(n + ':' + e.isTrusted + ':' + (e.data ?? '')), true);</script>`;
let asked = 0;
const server = createServer((q, r) => {
  asked++;
  if (q.url === '/file') { r.setHeader('content-disposition', 'attachment; filename="report.txt"'); return void r.end('the report'); }
  r.setHeader('content-type', 'text/html'); r.setHeader('access-control-allow-origin', '*'); r.end(q.url === '/small' ? '<p>small' : PAGE);
}).listen(0);
await new Promise((d) => server.once('listening', d));
const port = server.address().port; const base = `http://localhost:${port}`; const far = `http://127.0.0.1:${port}`;
const started = performance.now();
const child = spawn('/usr/bin/python3', ['probe/host2.py'], { stdio: ['pipe', 'pipe', 'inherit'], env: { ...process.env, TZ: 'Asia/Tokyo', WEBKIT_INSPECTOR_HTTP_SERVER: '127.0.0.1:4830' } });
const told = [];
createInterface({ input: child.stdout }).on('line', (line) => { if (line[0] !== '@') return console.log(line); const m = JSON.parse(line.slice(1)); told.push(m); if (m.kind === 'FAILED') show('HOST FAILED', m); });
const until = async (test, ms = 4000) => { for (const end = performance.now() + ms; performance.now() < end; await sleep(5)) { const found = told.find(test); if (found) return found; } return 'NEVER'; };
const host = async (what, view, more = {}) => { const from = told.length; child.stdin.write(JSON.stringify({ do: what, view, ...more }) + '\n'); return until((m) => told.indexOf(m) >= from && (m.kind === 'done' || m.kind === 'FAILED'), 15_000); };
const sockets = async () => { const html = await fetch('http://127.0.0.1:4830/', { signal: AbortSignal.timeout(3000) }).then((r) => r.text(), String); return [...new Set(html.match(/socket\/\d+\/\d+\/\w+/g) ?? [])]; };
async function inspect(known) {
  let path; for (let i = 0; i < 100 && !path; i++) { path = (await sockets()).find((p) => !known.has(p)); if (!path) await sleep(50); }
  known.add(path);
  const ws = new WebSocket(`ws://127.0.0.1:4830/${path}`); let target, id = 0; const waits = new Map(), events = [], worlds = [];
  const hear = (m) => {
    if (m.method === 'Target.targetCreated' && m.params.targetInfo.type === 'page') target = m.params.targetInfo.targetId;
    if (m.method === 'Target.didCommitProvisionalTarget') target = m.params.newTargetId;
    if (m.method === 'Target.dispatchMessageFromTarget') return hear(JSON.parse(m.params.message));
    if (m.method === 'Runtime.executionContextCreated') worlds.push(m.params.context);
    if (m.method) events.push(m); if (m.id) waits.get(m.id)?.(m);
  };
  ws.onmessage = ({ data }) => hear(JSON.parse(data)); await new Promise((d, e) => { ws.onopen = d; ws.onerror = () => e(new Error(`no socket ${path}`)); });
  for (let i = 0; i < 100 && !target; i++) await sleep(20);
  const send = (method, params = {}) => new Promise((d) => { const inner = ++id; setTimeout(() => d({ error: 'NO ANSWER' }), 2500); waits.set(inner, d); ws.send(JSON.stringify({ id: ++id, method: 'Target.sendMessageToTarget', params: { targetId: target, message: JSON.stringify({ id: inner, method, params }) } })); });
  const ask = async (expression, contextId) => { const a = await send('Runtime.evaluate', { expression, returnByValue: true, contextId }); return a.result?.result?.value ?? a.error ?? a.result?.result?.description ?? null; };
  const event = async (name, ms = 2500) => { for (const end = performance.now() + ms; performance.now() < end; await sleep(5)) { const at = events.findIndex((m) => m.method === name); if (at >= 0) return events.splice(at, 1)[0].params; } };
  for (const domain of ['Page', 'Runtime', 'Network']) await send(`${domain}.enable`);
  return { send, ask, event, events, worlds };
}
const known = new Set();
show('host ready ms', [(await until((m) => m.kind === 'ready', 15_000)).kind, performance.now() - started]);
show('10 first context', await host('open', 'one', { languages: ['fr-FR'] }));
await host('load', 'one', { uri: base + '/' }); show('10 first page loaded ms', [(await until((m) => m.kind === 'loaded')).uri, performance.now() - started]);
const one = await inspect(known);
let at = performance.now(); await host('open', 'two'); await host('load', 'two', { uri: base + '/' }); await until((m) => m.kind === 'loaded' && m.view === 'two'); show('10 warm context with its page ms', performance.now() - at);
const two = await inspect(known);

show('2 focus before', [await one.ask('document.hasFocus()'), await two.ask('document.hasFocus()')]);
for (const view of ['one', 'two']) await host('focus', view); await sleep(200);
show('2 focus after, both', [await one.ask('document.hasFocus()'), await two.ask('document.hasFocus()')]);
for (const [who, page] of [['one', one], ['two', two]]) {
  for (const id of ['i', 'a', 'e']) { await page.ask(`document.getElementById('${id}').focus(); heard.length = 0`); await sleep(80); await host('text', who, { text: 'é日本' }); await sleep(150); show(`1 text in ${id} of ${who}`, await page.ask(`(document.getElementById('${id}').value ?? document.getElementById('${id}').textContent) + ' ' + heard.join() + ' ' + document.getElementById('${id}').matches(':focus')`)); }
}
await one.ask(`document.getElementById('f').src = '${far}/'`); await sleep(900);
show('3 worlds', one.worlds.map(({ id, type, name, frameId }) => ({ id, type, name, frameId })));
for (const world of one.worlds.filter((w) => w.type === 'user')) show(`3 in our world ${world.id}`, await one.ask('location.host + typeof window.ours + typeof window.theirs', world.id));
const ours = one.worlds.filter((w) => w.type === 'user').at(0);
at = performance.now(); await one.ask(`tell('from our world')`, ours?.id); show('4 told', [await until((m) => m.kind === 'told'), performance.now() - at]);
show('4 page can tell', await one.ask('typeof window.webkit?.messageHandlers?.us'));

await one.send('Network.setInterceptionEnabled', { enabled: true }); await one.send('Network.addInterception', { url: '.*small', stage: 'request', isRegex: true });
await one.ask(`void fetch('/small').then((r) => r.text()).then((t) => (window.got = t))`); show('5 held', Boolean(await one.event('Network.requestIntercepted')));
await one.send('Network.removeInterception', { url: '.*small', stage: 'request', isRegex: true }); await sleep(500); show('5 got after removeInterception', await one.ask('window.got'));
await one.send('Network.setInterceptionEnabled', { enabled: false }); await sleep(500); show('5 got after interception is off', await one.ask('window.got'));

await host('offline', 'one', { on: true }); await sleep(200);
await one.ask(`window.got = 0; void fetch('/small?' + Math.random()).then((r) => (window.got = 'answer ' + r.status), (e) => (window.got = String(e)))`); await sleep(900);
show('6 offline, localhost', [await one.ask('window.got'), await one.ask('navigator.onLine')]);
await host('offline', 'one', { on: false }); await one.ask(`void fetch('/small?' + Math.random()).then((r) => (window.got = 'answer ' + r.status), (e) => (window.got = String(e)))`); await sleep(900); show('6 online again', await one.ask('window.got'));
show('7 dark before', await one.ask(`matchMedia('(prefers-color-scheme: dark)').matches`)); show('7 set', await one.send('Page.overrideUserPreference', { name: 'PrefersColorScheme', value: 'Dark' })); await sleep(200); show('7 dark after', await one.ask(`matchMedia('(prefers-color-scheme: dark)').matches`));

await two.ask(`document.getElementById('b').onclick = () => { location.href = '/file'; }`); await host('click', 'two', { x: 350, y: 20 }); show('8 download', await until((m) => m.kind === 'downloaded' || m.kind === 'download failed'));
try { show('8 file', readFileSync('/tmp/got-report.txt', 'utf8')); } catch (error) { show('8 file', String(error)); }
await two.ask(`document.getElementById('b').onclick = () => { window.open('/small'); }`); await host('click', 'two', { x: 350, y: 20 }); show('8 popup', await until((m) => m.kind === 'popup')); await until((m) => m.view === 'two+' && m.kind === 'loaded');
try { const popup = await inspect(known); show('8 popup through the inspector', await popup.ask('document.body.textContent + Boolean(opener)')); await popup.ask('window.close()'); show('8 popup closes', await until((m) => m.kind === 'close')); } catch (error) { show('8 popup inspector', String(error)); }
await two.ask(`document.getElementById('b').onclick = () => { const i = document.createElement('input'); i.type = 'file'; i.onchange = () => (window.picked = i.files[0].name); document.body.append(i); i.click(); }`); await host('click', 'two', { x: 350, y: 20 }); await sleep(500); show('8 chooser', [await until((m) => m.kind === 'chooser'), await two.ask('window.picked')]);
await two.ask(`navigator.geolocation.getCurrentPosition(() => {}, () => {}); Notification.requestPermission().then((p) => (window.allowed = p)); 0`); await sleep(600); show('8 permissions', [told.filter((m) => m.kind === 'permission'), await two.ask('window.allowed')]);
void two.ask(`window.sure = confirm('sure?')`); show('8 dialog', await until((m) => m.kind === 'dialog')); await sleep(300); show('8 dialog answered later', await host('answer', 'two')); await sleep(200); show('8 page heard', await two.ask('window.sure'));
show('9 zone, languages', [await one.ask(`Intl.DateTimeFormat().resolvedOptions().timeZone + new Date(0).getHours()`), await one.ask('navigator.languages.join()'), await two.ask('navigator.languages.join()')]);
const times = []; for (let i = 0; i < 8; i++) { at = performance.now(); const from = told.length; await host('open', `n${i}`); await host('load', `n${i}`, { uri: base + '/small' }); await until((m) => told.indexOf(m) >= from && m.kind === 'loaded'); times.push(Math.round(performance.now() - at)); await host('shut', `n${i}`); } show('10 eight more contexts ms', times);
show('10 memory', execFileSync('ps', ['-A', '-o', 'rss=,args='], { encoding: 'utf8' }).split('\n').filter((l) => /host2|WebKit/.test(l)).map((l) => l.trim().slice(0, 90)));
child.kill(); process.exit(0);
