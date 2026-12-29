// 8 tests at once ask for a port and wait 10 ms for their server, which never comes. Who answers is a stranger.
import { connect, createServer } from 'node:net';
const mode = process.argv[2], end = Date.now() + 55_000;
const listen = (port) => new Promise((ok, no) => { const s = createServer().once('error', no).listen(port, '127.0.0.1', () => ok(s)); });
const close = (s) => new Promise((ok) => s.close(ok));
async function pick(i) {
  if (mode === 'system') { const s = await listen(0), { port } = s.address(); await close(s); return port; }
  for (;;) { const port = 12000 + i * 1000 + Math.floor(Math.random() * 1000); try { await close(await listen(port)); return port; } catch {} }
}
const answers = (port) => new Promise((ok) => { const c = connect(port, '127.0.0.1', () => { c.destroy(); ok(true); }).on('error', () => ok(false)); });
const waiting = new Set(); let asked = 0, clashes = 0, strangers = 0;
await Promise.all(Array.from({ length: 8 }, async (_, i) => { while (Date.now() < end) {
  const port = await pick(i); asked++; if (waiting.has(port)) clashes++; waiting.add(port);
  const until = Date.now() + 10; while (Date.now() < until) if (await answers(port)) { strangers++; break; }
  waiting.delete(port); } }));
console.log(JSON.stringify({ mode, asked, clashes, strangers }));
