// What our script costs a new page and a page that loads, in a process of its own each time. usage: script.mjs <injected.js> <rounds>
import { chromium } from '@playwright/test';
import { transformSync } from 'esbuild';
import { readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { cpus } from 'node:os';
const source = readFileSync(process.argv[2], 'utf8'), rounds = Number(process.argv[3]);
const small = transformSync(source, { minify: true }).code;
const timed = (code) => `(() => { const from = performance.now(); ${code}\n; globalThis.__took = performance.now() - from; })()`;
const VARIANTS = {
  nothing: '0',
  parsed: `if (globalThis.never) { ${source} }`,
  text: `globalThis.__source = ${JSON.stringify(source)}`,
  now: source,
  small,
  timed: timed(source),
};
const server = createServer((asked, answer) => { answer.setHeader('content-type', 'text/html'); answer.end('<!doctype html><title>x</title><button>more</button>'); });
await new Promise((resume) => server.listen(0, '127.0.0.1', resume));
const url = `http://127.0.0.1:${server.address().port}/`;
const browser = await chromium.launch({ channel: 'chromium-headless-shell' });
const all = {};
const keep = (name, value) => (all[name] ??= []).push(value);
const root = await browser.newBrowserCDPSession();
const names = Object.keys(VARIANTS);
for (let round = -2; round < rounds; round++) {
  for (let at = 0; at < names.length; at++) {
    const name = names[(at + round + names.length * 2) % names.length];
    const context = await browser.newContext(), page = await context.newPage(), cdp = await context.newCDPSession(page);
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Runtime.evaluate', { expression: '1' });
    const from = performance.now();
    await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: VARIANTS[name], worldName: 'ours', runImmediately: true });
    const blank = performance.now() - from;
    const loaded = new Promise((resume) => cdp.once('Page.loadEventFired', resume));
    const start = performance.now();
    await cdp.send('Page.navigate', { url });
    await loaded;
    const load = performance.now() - start;
    if (round >= 0) { keep(`${name} blank`, blank); keep(`${name} load`, load); }
    if (name === 'timed' && round >= 0) {
      const { frameTree } = await cdp.send('Page.getFrameTree');
      const { executionContextId } = await cdp.send('Page.createIsolatedWorld', { frameId: frameTree.frame.id, worldName: 'ours' });
      keep('run, by itself', (await cdp.send('Runtime.evaluate', { expression: '__took', contextId: executionContextId })).result.value);
    }
    await context.close();
  }
}
await browser.close();
server.close();
const middle = (list) => [...list].sort((a, b) => a - b)[list.length >> 1];
console.log(`${cpus()[0].model}; ${source.length} characters, small ${small.length}; ${rounds} rounds, ms\n\n| script | on the blank page | more than nothing | page load | more than nothing |\n|---|---|---|---|---|`);
const more = (name, what) => { const d = all[`${name} ${what}`].map((ms, at) => ms - all[`nothing ${what}`][at]), m = d.reduce((x, y) => x + y) / d.length; return `${m.toFixed(1)} ± ${(1.96 * Math.sqrt(d.reduce((x, y) => x + (y - m) ** 2, 0) / (d.length - 1) / d.length)).toFixed(1)}`; };
for (const name of names) console.log(`| ${name} | ${middle(all[`${name} blank`]).toFixed(1)} | ${more(name, 'blank')} | ${middle(all[`${name} load`]).toFixed(1)} | ${more(name, 'load')} |`);
console.log(`\nrunning it, as the page itself sees it: ${middle(all['run, by itself']).toFixed(1)}`);
