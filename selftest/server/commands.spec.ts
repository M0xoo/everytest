// `everytest cloud runs | run | wait | stop`: what they print, how they end, and what a key opens.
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
