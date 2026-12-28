// Runs tests with --watch and checks what it tells to a program that shows the run, and what is kept of a run.
// usage: node watch.mjs <everytest binary>   (EVERYTEST_RUNTIME=node has Node run the tests)
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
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
  const git = (...options) => new Promise((resolve) => {
    execFile('git', ['-c', 'user.name=a', '-c', 'user.email=a@b', ...options], { cwd: directory }, (error, stdout) => resolve(stdout.trim()));
  });
  await git('init', '-b', 'topic');
  await git('remote', 'add', 'origin', 'https://someone:secret@example.com/owner/shop.git');
  await git('commit', '--allow-empty', '-m', 'first');
  const [first, found, ...others] = events(await check('--list', '--watch'));
  assert.equal(first.event, 'run');
  assert.deepEqual([first.version, first.root, first.project, first.branch], [1, directory, 'example.com/owner/shop', 'topic']);
  assert.equal(first.commit, await git('rev-parse', 'HEAD'));
  assert(first.id && first.machine && Math.abs(first.started - Date.now()) < 60_000);
  assert.equal(found.event, 'found');
  assert.deepEqual(found.tests.map(({ file }) => file), ['a.spec.ts', 'a.spec.ts']);
  // The same as Playwright calls them.
  assert.deepEqual(found.tests.map(({ id }) => id), ['4bb17c2992a2b9ccc470-e796f05a9d9c030cc0ef', '4bb17c2992a2b9ccc470-99aced6d7da4bbe1fc58']);
  assert.deepEqual(found.tests.map(({ titles, line }) => [titles.at(-1), line]), [['buys', 2], ['does nothing', 8]]);
  assert.equal(others.pop().event, 'finished');
  assert(others.every(({ event }) => event === 'printed'));
  assert(!existsSync(at('.everytest/runs')));
  const [buys, nothing] = found.tests.map(({ id }) => id);

  assert(buys && nothing && buys !== nothing);

  const run = await check('--watch');
  assert.equal(run.code, 1, run.stderr);
  const all = events(run);
  const of = (test) => all.filter((event) => event.test === test);
  const only = (test, name) => of(test).filter(({ event }) => event === name);
  assert.deepEqual(all.slice(0, 2).map(({ event }) => event), ['run', 'found']);
  assert.notEqual(all[0].id, first.id);
  assert(all.some(({ event, text }) => event === 'printed' && text.includes('hello')));
  assert.deepEqual(only(nothing, 'ended').map(({ status }) => status), ['passed']);
  const [began] = of(buys);
  assert.equal(began.event, 'began');
  assert(began.at > 0 && began.worker === 0);
  const [ended] = only(buys, 'ended');
  assert.deepEqual([ended.status, ended.errors.length, ended.errors[0].file, ended.errors[0].line], ['failed', 1, 'a.spec.ts', 6]);
  assert.match(ended.errors[0].message, /Send/);

  if (!byNode) {
    const steps = only(buys, 'step_began');
    const step = (part) => steps.find(({ title }) => title.includes(part));
    assert.deepEqual([step('goto').file, step('goto').line, step('click').line], ['a.spec.ts', 4, 6]);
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

  const { event, passed, problem } = all.at(-1);
  assert.deepEqual([event, passed, problem], ['finished', false, null]);

  // Nobody who does not ask gets any of it.
  const plain = await check();
  assert(!plain.stdout.includes('"event"'));
  const last = at('.everytest/last-run.json');
  if (existsSync(last)) assert.doesNotMatch(readFileSync(last, 'utf8'), /"(areas|similar_areas|picture)"/);

  // The same is kept of every run, with the pictures and the code beside it.
  const runs = at('.everytest/runs');
  const kept = () => readdirSync(runs).filter((name) => name !== '.gitignore').sort();
  const read = (name) => readFileSync(join(runs, name, 'events.jsonl'), 'utf8').trim().split('\n').map((line) => JSON.parse(line));
  assert.equal(kept().length, 2);
  const [watched, unwatched] = kept();
  const without = ({ event, ...rest }) => (event === 'screen' ? { event, test: rest.test, at: rest.at } : { event, ...rest });
  assert.deepEqual(read(watched).map(without), all.map(without));
  const record = read(unwatched);
  assert.deepEqual([record[0].event, record[0].branch, record.at(-1).event], ['run', 'topic', 'finished']);
  assert.deepEqual(record.filter(({ event }) => event === 'ended').map(({ status }) => status).sort(), ['failed', 'passed']);
  assert.equal(readFileSync(join(runs, unwatched, 'sources/a.spec.ts.txt'), 'utf8'), FILES['a.spec.ts']);
  const pictures = record.filter(({ event }) => event === 'screen').map(({ shows }) => shows.file);
  assert(byNode || pictures.length > 0);
  for (const picture of pictures) assert.equal(readFileSync(join(runs, unwatched, 'pictures', picture)).toString('hex', 0, 2), 'ffd8');
  await check('--record', 'false');
  assert.equal(kept().length, 2);
  // The code that is kept is not taken for tests.
  assert.equal(events(await check('--list', '--watch'))[1].tests.length, 2);

  // No password gets into it, wherever it was typed. The second test fails, so its report says all steps.
  writeFileSync(at('b.spec.ts'), `import { test, expect } from '@playwright/test';
const secret = process.env.SHOP_SECRET;
const FORM = '<input aria-label="Name"><input type="password" aria-label="Password"><p></p>';
test('signs in', async ({ page }) => {
  await page.setContent(FORM);
  await page.getByLabel('Name').fill('Ada');
  await page.getByLabel('Password').fill(secret);
  await page.getByLabel('Password').pressSequentially(secret);
  await page.keyboard.insertText(secret);
  await page.getByLabel('Name').pressSequentially(' Lovelace');
  console.log('typed ' + secret);
  await page.goto('/?password=' + encodeURIComponent(secret));
  await expect(page.getByRole('heading')).toHaveText(secret);
});
test('signs in by keys', async ({ page }) => {
  await page.setContent(FORM);
  await page.getByLabel('Name').focus();
  await page.keyboard.type('Grace\\t' + secret);
  await page.getByLabel('Password').press('7');
  await page.keyboard.press('8');
  await page.keyboard.down('9');
  await page.keyboard.up('9');
  await page.getByLabel('Name').press('x');
  await page.getByLabel('Password').press('End');
  await page.getByLabel('Password').fill('123');
  await Promise.all([page.getByLabel('Password').pressSequentially(secret, { delay: 100 }), page.waitForTimeout(150).then(() => { throw new Error('Enough'); })]);
});
`);
  env.SHOP_SECRET = 'hunter 2&!';
  const { stdout } = await check('--watch', 'b.spec.ts');
  const said = readFileSync(join(runs, kept().at(-1), 'events.jsonl'), 'utf8');
  for (const text of [stdout, said]) {
    const leaks = text.split('\n').filter((line) => /hunter|(?:press|down|up|fill)\('(?:7|8|9|123)'\)/.test(line));
    assert.deepEqual(leaks.map((line) => line.slice(0, 500)), []);
    assert.match(text, /press\('x'\)/);
  }
  if (!byNode) {
    const [begun, ended] = ['step_began', 'step_ended'].map((name) => events({ stdout }).filter(({ event }) => event === name));
    const titles = begun.map(({ test, step, title }) => ended.find((end) => end.test === test && end.step === step)?.title ?? title)
      .filter((title) => /\.(fill|press|type|insertText|down|up)\(/.test(title));
    assert.deepEqual(titles.map((title) => title.replace(/^.*\.(?=(fill|press|type|insertText|down|up)\()/, '')), [
      "fill('Ada')", "fill('•••')", "type('•••')", "insertText('•••')", "type(' Lovelace')",
      "type('•••')", "press('•••')", "press('•••')", "down('•••')", "up('•••')", "press('x')", "press('End')", "fill('•••')", "type('•••')",
    ]);
  }
  console.log('watch.mjs: all is told and kept');
} finally {
  await new Promise((resolve) => execFile(binary, ['stop'], { cwd: directory, env }, resolve));
  rmSync(directory, { recursive: true, maxRetries: 5 });
}
