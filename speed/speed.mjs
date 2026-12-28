// median time per kind of test, both tools in turns
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
const [everytest] = process.argv.slice(2);
mkdirSync('tests', { recursive: true });
writeFileSync('server.mjs', `import { createServer } from 'node:http';
const script = 'const x = [];'+ 'for (let i = 0; i < 2e6; i++) x[i % 100] = i;'.repeat(3);
createServer((q, s) => { if (q.url.endsWith('.js')) s.writeHead(200, {'content-type':'text/javascript'}).end(script); else s.writeHead(200, {'content-type':'text/html'}).end('<link rel=icon href="data:,"><script src="/a.js"></script><script src="/b.js"></script><button onclick="this.textContent+=1">Go</button><div contenteditable>text</div>'); }).listen(4400);`);
const config = (use) => `import { defineConfig, devices } from '@playwright/test';
export default defineConfig({ testDir: './tests', workers: Number(process.env.WORKERS), fullyParallel: true, use: { ...devices['Desktop Chrome'], baseURL: 'http://127.0.0.1:4400', ${use} }, webServer: { command: 'node server.mjs', port: 4400 } });`;
const kinds = {
  nothing: '() => {}', page: 'async ({ page }) => { page.url(); }',
  goto: "async ({ page }) => { await page.goto('/'); }",
  click: "async ({ page }) => { await page.goto('/'); await page.getByRole('button').click(); await expect(page.getByRole('button')).toHaveText('Go1'); }",
  keys: "async ({ page }) => { await page.goto('/'); await page.locator('div').click(); for (let i = 0; i < 20; i++) await page.keyboard.press('a'); await expect(page.locator('div')).toContainText('aaaa'); }",
  evaluate: "async ({ page }) => { await page.goto('/'); for (let i = 0; i < 50; i++) await page.evaluate((n) => n + 1, i); }",
};
for (const [name, body] of Object.entries(kinds)) writeFileSync(`tests/${name}.spec.ts`, `import { test, expect } from '@playwright/test';\nfor (let i = 0; i < 20; i++) test('${name} ' + i, ${body});\n`);
const middle = (list) => list.sort((a, b) => a - b)[Math.floor(list.length / 2)];
for (const [title, use] of [['plain', ''], ['like quill', "ignoreHTTPSErrors: true, trace: 'on-first-retry', contextOptions: { permissions: ['clipboard-read', 'clipboard-write'] },"]]) for (const workers of ['1', '2']) {
  writeFileSync('playwright.config.ts', config(use));
  const times = { playwright: {}, everytest: {} }; const whole = { playwright: [], everytest: [] };
  for (let round = 0; round < 4; round++) for (const tool of round % 2 ? ['everytest', 'playwright'] : ['playwright', 'everytest']) {
    const command = tool === 'playwright' ? ['node_modules/.bin/playwright', 'test'] : [everytest, 'check', '--no-session'];
    const start = Date.now();
    const { stdout, stderr } = spawnSync(command[0], [...command.slice(1), '--reporter=json'], { encoding: 'utf8', maxBuffer: 1e9, env: { ...process.env, WORKERS: workers } });
    if (round === 0) { if (tool === 'everytest') console.log(stderr.slice(0, 500)); continue; }
    whole[tool].push(Date.now() - start);
    const visit = (suite) => { for (const spec of suite.specs ?? []) { const [r] = spec.tests[0].results; if (r.status !== 'passed') console.log('FAILED', tool, spec.title, r.error?.message); (times[tool][spec.title.split(' ')[0]] ??= []).push(r.duration); } for (const child of suite.suites ?? []) visit(child); };
    for (const suite of JSON.parse(stdout.slice(stdout.indexOf('{'))).suites) visit(suite);
  }
  console.log(`== ${title}, workers ${workers}: whole run playwright ${middle(whole.playwright)} ms, everytest ${middle(whole.everytest)} ms`);
  for (const kind of Object.keys(kinds)) console.log(kind.padEnd(10), 'playwright', middle(times.playwright[kind]).toFixed(1), 'everytest', middle(times.everytest[kind]).toFixed(1));
}
