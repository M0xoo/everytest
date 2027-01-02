// `everytest cloud runs | run | wait | stop | again`: what they print, how they end, and what a key opens.
import { mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type Server, type Somebody, enter, everytest, expect, test } from './team';

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');
const found = { event: 'found', tests: [{ id: 'pays', project: '', file: 'a.spec.ts', line: 3, titles: ['pays'], plugins: [] }] };
const began = { event: 'began', test: 'pays', attempt: 0, carries_on: false, at: 0, worker: 0 };
const ended = (error?: string) =>
  ({ event: 'ended', test: 'pays', status: error ? 'failed' : 'passed', duration: 5, kept: false, errors: error ? [{ message: error }] : [], page_errors: [] });
const finished = (passed: boolean) => ({ event: 'finished', passed, duration: 9 });

async function project(server: Server, somebody: Somebody, id: string) {
  await somebody.ask('POST', `/accounts/${somebody.account}/projects`, { id });
  const { key } = (await somebody.ask('POST', `/accounts/${somebody.account}/keys`, { name: 'CI', project: id })).body;
  const send = async (path: string, body: string) => {
    const answer = await fetch(`${server.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${key}` }, body });
    expect(answer.status).toBe(200);
    return answer.json() as any;
  };
  return {
    key: key as string,
    begin: async (name: string) => (await send('/runs', JSON.stringify({ id: name, branch: 'main' }))).id as string,
    tell: (run: string, from: number, text: string) => send(`/runs/${run}/events?from=${from}`, text),
  };
}

test('runs are listed, shown, waited for and stopped', async ({ server, person, request }) => {
  const ivy = await enter(server, person, request, 'ivy');
  const { run: command } = person('ivy');
  const shop = await project(server, ivy, 'shop');
  const blog = await project(server, ivy, 'blog');
  expect((await command(['cloud', 'runs'])).stdout).toContain('There are no runs yet');

  const [red, green, going] = [await shop.begin('red'), await blog.begin('green'), await shop.begin('going')];
  await shop.tell(red, 0, lines(found, began, ended('no button'), finished(false)));
  await blog.tell(green, 0, lines(found, began, ended(), finished(true)));

  const all = await command(['cloud', 'runs']);
  expect(all.exitCode, all.stderr).toBe(0);
  expect(all.stdout.trim().split('\n').map(line => line.trim())).toEqual([
    `· ${going} #3 shop (main) goes on: 0 of 0 tests ran, 0 failed`,
    `✓ ${green} #2 blog (main) passed: 1 of 1 tests ran, 0 failed`,
    `✗ ${red} #1 shop (main) failed: 1 of 1 tests ran, 1 failed`,
  ]);
  const some = JSON.parse((await command(['cloud', 'runs', 'ivy/shop', '--limit', '1', '--json'])).stdout);
  expect(some).toMatchObject({ runs: [{ id: going }], more: true });
  expect((await command(['cloud', 'runs', 'ivy/../me'])).exitCode).toBe(1);

  expect((await command(['cloud', 'run', red])).stdout).toContain('no button');
  expect((await command(['cloud', 'run', `${server.address}/runs/${red}?test=pays`])).stdout).toContain('no button');
  expect(JSON.parse((await command(['cloud', 'run', red, '--json'])).stdout)).toMatchObject({ id: red, state: 'failed', failed: 1 });

  expect((await command(['cloud', 'wait', green])).exitCode).toBe(0);
  expect((await command(['cloud', 'wait', red])).exitCode).toBe(1);
  const unknown = await command(['cloud', 'wait', 'r_nobody']);
  expect([unknown.exitCode, unknown.stderr.includes('there is no such run')]).toEqual([4, true]);

  const waits = command(['cloud', 'wait', going, '--json']);
  await shop.tell(going, 0, lines(found, began));
  const stopped = await command(['cloud', 'stop', going]);
  expect([stopped.exitCode, stopped.stdout]).toEqual([0, expect.stringContaining('stopped: 0 of 1 tests ran, 0 failed. somebody stopped it')]);
  const waited = await waits;
  expect(waited.exitCode, waited.stderr).toBe(3);
  expect(JSON.parse(waited.stdout)).toMatchObject({ id: going, state: 'stopped' });
});

test('a key opens the runs of its project, and goes to its own server only', async ({ server, person, request }) => {
  const jon = await enter(server, person, request, 'jon');
  const shop = await project(server, jon, 'shop');
  const blog = await project(server, jon, 'blog');
  const [mine, other] = [await shop.begin('mine'), await blog.begin('other')];
  const { run } = person('nobody');
  const command = (given: string[]) => run(given, { EVERYTEST_KEY: shop.key });
  expect(JSON.parse((await command(['cloud', 'runs', '--json'])).stdout).runs).toMatchObject([{ id: mine }]);
  const hidden = await command(['cloud', 'run', other]);
  expect([hidden.exitCode, hidden.stderr]).toEqual([1, expect.stringContaining('only opens the runs of its own project')]);
  const elsewhere = await command(['cloud', 'run', `https://tests.example.com/runs/${mine}`]);
  expect([elsewhere.exitCode, elsewhere.stderr]).toEqual([1, expect.stringContaining('nothing here opens')]);
});

test('the tests of a run are run again, all of them or those that failed', async ({ server, person, request }) => {
  const mia = await enter(server, person, request, 'mia');
  const shop = await project(server, mia, 'shop');
  const { run, home } = person('nobody');
  const folder = join(home, 'tests [new]');
  mkdirSync(folder);
  const write = (name: string, body: string) => writeFileSync(join(folder, name), `import { test } from 'everytest';\n${body}\n`);
  writeFileSync(join(home, 'playwright.config.ts'), `export default { testDir: 'tests [new]', projects: [{ name: 'one' }, { name: 'two' }] };`);
  write('pay.spec.ts', `test('opens › closes', () => {});\ntest('pays', () => { if (test.info().project.name === 'one' && !process.env.MENDED) throw new Error('no money'); });`);
  write('old.spec.ts', `test('goes away', () => {});`);
  const env = { EVERYTEST_KEY: shop.key, CI: '1' };
  expect((await run(['check'], env)).exitCode).toBe(1);
  const [red] = (await mia.ask('GET', '/accounts/mia/runs')).body.runs;
  expect(red).toMatchObject({ state: 'failed', tests: 6, failed: 1 });

  // A test that is new since then is not part of it.
  write('new.spec.ts', `test('is new', () => {});`);
  const failed = await run(['cloud', 'again', red.id, '--failed'], env);
  expect(failed.exitCode, failed.stderr).toBe(1);
  expect(failed.stdout).toMatch(/\b1 failed/);
  expect(failed.stdout).not.toContain('passed');
  const mended = await run(['cloud', 'again', red.id, '--failed'], { ...env, MENDED: '1' });
  expect([mended.exitCode, mended.stdout]).toEqual([0, expect.stringMatching(/\b1 passed/)]);
  const [, , first] = (await mia.ask('GET', '/accounts/mia/runs')).body.runs;
  expect(first.id).toBe(red.id);

  rmSync(join(folder, 'old.spec.ts'));
  const all = await run(['cloud', 'again', `${server.address}/runs/${red.id}`], { ...env, MENDED: '1' });
  expect([all.exitCode, all.stdout]).toEqual([0, expect.stringMatching(/\b4 passed/)]);
  expect(all.stderr).toContain('2 of 6 tests of that run are not in this project any more');

  rmSync(join(folder, 'pay.spec.ts'));
  const gone = await run(['cloud', 'again', red.id], env);
  expect([gone.exitCode, gone.stderr]).toEqual([1, expect.stringContaining('none of the tests of that run are in this project')]);
  const going = await shop.begin('going');
  const early = await run(['cloud', 'again', going], env);
  expect([early.exitCode, early.stderr]).toEqual([1, expect.stringContaining('is not over yet')]);
});
