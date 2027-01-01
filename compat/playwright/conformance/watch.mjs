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
  // No step waits for one, unless asked to.
  assert.equal(pictures.length, byNode ? 0 : 1);
  if (!byNode) {
    const failed = record.find(({ event, title }) => event === 'step_began' && title.includes("'Send'"));
    assert(record.find(({ event }) => event === 'screen').at >= failed.start + 900);
  }
  for (const picture of pictures) assert.equal(readFileSync(join(runs, unwatched, 'pictures', picture)).toString('hex', 0, 2), 'ffd8');
  await check('--record', 'pictures');
  // Then there is one before the step that fails, and not only at the end.
  const early = (name) => read(name).findIndex(({ event }) => event === 'screen') < read(name).findIndex(({ event, error }) => event === 'step_ended' && error);
  if (!byNode) assert.deepEqual([early(unwatched), early(kept().at(-1))], [false, true]);
  rmSync(join(runs, kept().at(-1)), { recursive: true });
  // A test that is carried on with stays in the run it began in.
  const waits = events(await check('a.spec.ts:2', '--watch', '--continue=always'));
  const goesOn = events(await check('a.spec.ts:2', '--watch', '--continue=always'));
  if (!byNode) {
    assert(waits.some(({ event, kept }) => event === 'ended' && kept));
    assert.equal(goesOn[0].id, waits[0].id);
    assert.equal(kept().length, 3);
    assert.equal(read(kept().at(-1)).filter(({ event }) => event === 'finished').length, 2);
  }
  // So does what follows a test.
  writeFileSync(at('b.spec.ts'), `import { test } from '@playwright/test';
    test.afterEach(() => { throw new Error('untidy'); });
    test('leaves', async ({ page }) => { await page.goto('/'); });`);
  assert.equal(events(await check('b.spec.ts', '--watch'))[0].event, 'run');
  await check('b.spec.ts');
  assert.equal(read(kept().at(-1)).filter(({ event }) => event === 'screen').length, byNode ? 0 : 1);
  rmSync(at('b.spec.ts'));
  // Whether a result is right is another matter than what it is.
  writeFileSync(at('c.spec.ts'), `import { test, expect } from '@playwright/test';
    test('fails as it should', () => { test.fail(); expect(1).toBe(2); });
    test('passes though it should not', () => { test.fail(); });
    test('passes at last', ({}, info) => expect(info.retry).toBe(1));
    test('is left out', () => { test.skip(); });`);
  const told = events(await check('c.spec.ts', '--watch', '--retries=1', '-j1'));
  const named = new Map(told.find(({ event }) => event === 'found').tests.map(({ id, titles }) => [id, titles.at(-1)]));
  const results = told.filter(({ event }) => event === 'ended');
  assert.deepEqual(results.map(({ test, status, is_failure, errors }) => [named.get(test), status, is_failure, errors.length]), [
    ['fails as it should', 'failed', false, 1],
    ['passes though it should not', 'passed', true, 1],
    ['passes at last', 'failed', true, 1],
    ['is left out', 'skipped', false, 0],
    // Second tries come after all others.
    ['passes though it should not', 'passed', true, 1],
    ['passes at last', 'passed', false, 0],
  ]);
  rmSync(at('c.spec.ts'));
  for (const name of kept().slice(2)) rmSync(join(runs, name), { recursive: true });
  await check('--record', 'false');
  assert.equal(kept().length, 2);
  // The code that is kept is not taken for tests.
  assert.equal(events(await check('--list', '--watch'))[1].tests.length, 2);
  console.log('watch.mjs: all is told and kept');
} finally {
  await new Promise((resolve) => execFile(binary, ['stop'], { cwd: directory, env }, resolve));
  rmSync(directory, { recursive: true, maxRetries: 5 });
}
