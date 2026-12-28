// Runs tests with --watch and checks what it tells to a program that shows the run.
// usage: node watch.mjs <everytest binary>   (EVERYTEST_RUNTIME=node has Node run the tests)
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const binary = resolve(process.argv[2]);
const byNode = process.env.EVERYTEST_RUNTIME === 'node';
const directory = realpathSync(mkdtempSync('/tmp/everytest-'));
const at = (name) => join(directory, name);
const env = { ...process.env, NO_COLOR: '1', XDG_CACHE_HOME: at('cache') };
delete env.CI;

const FILES = {
  'playwright.config.ts': `import { defineConfig } from '@playwright/test';
    export default defineConfig({ use: { baseURL: 'http://127.0.0.1:4479', actionTimeout: 900 },
      webServer: { command: 'node server.mjs', port: 4479, reuseExistingServer: false } });`,
  'server.mjs': `import { createServer } from 'node:http';
    createServer((request, response) => {
      if (request.url === '/missing.css') return response.writeHead(404).end();
      response.setHeader('content-type', 'text/html').end('<link rel="stylesheet" href="/missing.css"><h1>Shop</h1><button>Save</button><div><template shadowrootmode="open">Bare</template></div>');
    }).listen(4479, '127.0.0.1');`,
  'a.spec.ts': `import { test, expect } from '@playwright/test';
test('buys', async ({ page }) => {
  console.log('hello');
  await page.goto('/');
  await test.step('looks', () => expect(page.getByRole('heading')).toHaveText('Shop'));
  await page.getByRole('button', { name: 'Send' }).click();
});
test('does nothing', () => {});
`,
};
for (const [name, text] of Object.entries(FILES)) writeFileSync(at(name), text);

const check = (...options) => new Promise((resolve) => {
  execFile(binary, ['check', ...options], { cwd: directory, env, maxBuffer: 1 << 28 }, (error, stdout, stderr) => {
    resolve({ stdout, stderr, code: error?.code ?? 0 });
  });
});
const events = ({ stdout }) => stdout.trim().split('\n').map((line) => JSON.parse(line));

try {
  const [found, ...others] = events(await check('--list', '--watch'));
  assert.equal(found.event, 'found');
  assert.equal(found.root, directory);
  assert.deepEqual(found.tests.map(({ titles, line }) => [titles.at(-1), line]), [['buys', 2], ['does nothing', 8]]);
  assert(others.every(({ event }) => event === 'printed'));
  const [buys, nothing] = found.tests.map(({ id }) => id);

  assert(buys && nothing && buys !== nothing);

  const run = await check('--watch');
  assert.equal(run.code, 1, run.stderr);
  const all = events(run);
  const of = (test) => all.filter((event) => event.test === test);
  const only = (test, name) => of(test).filter(({ event }) => event === name);
  assert.equal(all[0].event, 'found');
  assert(all.some(({ event, text }) => event === 'printed' && text.includes('hello')));
  assert.deepEqual(only(nothing, 'ended').map(({ status }) => status), ['passed']);
  assert.equal(of(buys)[0].event, 'began');
  const [ended] = only(buys, 'ended');
  assert.deepEqual([ended.status, ended.errors.length, ended.errors[0].line], ['failed', 1, 6]);
  assert.match(ended.errors[0].message, /Send/);

  if (!byNode) {
    const steps = only(buys, 'step_began');
    const step = (part) => steps.find(({ title }) => title.includes(part));
    assert.deepEqual([step('goto').line, step('click').line], [4, 6]);
    assert.equal(step('toHaveText').parent, step('looks').step);
    const results = only(buys, 'step_ended');
    assert.equal(results.length, steps.length);
    assert.match(results.find(({ step: id }) => id === step('click').step).error, /no element matches/);
    const pictures = only(buys, 'screen');
    assert(pictures.length > 0 && pictures.every(({ shows, at }) => shows.picture.startsWith('/9j/') && at >= 0));
    assert.equal(new Set(pictures.map(({ shows }) => shows.picture)).size, pictures.length);
    const requests = only(buys, 'request').map(({ url, status, kind }) => [new URL(url).pathname, status, kind]);
    assert.deepEqual(requests.find(([path]) => path === '/'), ['/', 200, 'document']);
    assert.deepEqual(requests.find(([path]) => path === '/missing.css'), ['/missing.css', 404, 'stylesheet']);
  }
  const [{ view }] = only(buys, 'seen');
  const line = view.lines.findIndex((line) => line.includes('button "Save"'));
  assert(view.lines.some((line) => line.includes('Bare')), view.lines.join('\n'));
  assert.equal(view.areas.length, view.lines.length);
  assert(view.areas[line].every((side) => side > 0), view.areas[line]);
  assert.equal(view.size.length, 2);

  // Nobody who does not ask gets any of it.
  const plain = await check();
  assert(!plain.stdout.includes('"event"'));
  const last = at('.everytest/last-run.json');
  if (existsSync(last)) assert.doesNotMatch(readFileSync(last, 'utf8'), /"(areas|similar_areas|picture)"/);
  console.log('watch.mjs: all is told');
} finally {
  await new Promise((resolve) => execFile(binary, ['stop'], { cwd: directory, env }, resolve));
  rmSync(directory, { recursive: true, maxRetries: 5 });
}
