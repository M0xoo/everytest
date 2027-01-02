// Pull requests that are told how their runs go, by a plugin that stands in for the service.
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { type Server, enter, expect, serve, test as base } from './team';

const PLUGIN = JSON.stringify(join(__dirname, 'news.mjs'));

const test = base.extend({
  server: [
    async ({ shape }, use) => {
      const server = await serve(shape, `connections: { stand-in: { plugin: ${PLUGIN} } }\n`);
      await use(server);
      await server.end();
    },
    { scope: 'worker' },
  ],
});

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');
const found = { event: 'found', tests: [{ id: 'pays', project: '', file: 'a.spec.ts', line: 3, titles: ['shop', 'pays'], plugins: [] }] };
const began = { event: 'began', test: 'pays', attempt: 0, carries_on: false, at: 0, worker: 0 };
const ended = (error?: string) => ({ event: 'ended', test: 'pays', status: error ? 'failed' : 'passed', duration: 5, kept: false, errors: error ? [{ message: error }] : [], page_errors: [] });
const begin = (pull: string) => lines({ event: 'run', version: 1, id: 'one', started: 1, root: '', pull }, found, began);
const RED = lines(ended('no button'), { event: 'finished', passed: false, duration: 9 });
const GREEN = lines(ended(), { event: 'finished', passed: true, duration: 9 });

/** The project of somebody, a job of their repository, and what the service was told for it. */
async function shop(server: Server, person: any, request: any, name: string) {
  const owner = await enter(server, person, request, name);
  const repository = `${name}/shop`;
  expect((await owner.ask('POST', `/accounts/${owner.account}/projects`, { id: 'shop' })).status).toBe(200);
  expect((await owner.ask('POST', `/accounts/${owner.account}/repositories`, { name: repository })).status).toBe(200);
  const query = new URLSearchParams({ audience: server.address, repository, repository_id: name });
  const given = await fetch(`${server.service}/job?${query}`, { headers: { authorization: 'Bearer of-this-job' } });
  const { value: token } = await given.json() as any;
  const shown = await fetch(`${server.address}/v1/jobs`, { method: 'POST', body: JSON.stringify({ token, project: `${owner.account}/shop` }) });
  const { key } = await shown.json() as any;
  const send = async (path: string, body: string, by = key) => {
    const answer = await fetch(`${server.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${by}` }, body });
    expect(answer.status, await answer.clone().text()).toBe(200);
    return answer.json() as any;
  };
  const read = (file: string) => (existsSync(join(server.folder, file)) ? readFileSync(join(server.folder, file), 'utf8') : '');
  return {
    owner,
    repository,
    pull: `https://git.example/${repository}/pull/7`,
    begin: async (id: string, by = key) => (await send('/runs', JSON.stringify({ id, branch: 'cart' }), by)).id as string,
    tell: (run: string, from: number, text: string, by = key) => send(`/runs/${run}/events?from=${from}`, text, by),
    told: () => read('told.log').split('\n').filter(Boolean).map(line => JSON.parse(line)).filter(told => told.id === name),
    comments: () => JSON.parse(read('comments.json') || '[]').filter((comment: any) => comment.project === `${owner.account}/shop`),
  };
}

const answers = (server: Server, ...codes: string[]) => writeFileSync(join(server.folder, 'answers.json'), JSON.stringify(codes));

test('a pull request has one comment, which the next run renews', async ({ server, person, request }) => {
  const its = await shop(server, person, request, 'rosa-renews');
  const red = await its.begin('red');
  await its.tell(red, 0, begin(its.pull));
  await expect.poll(() => its.told().length).toBe(1);
  await its.tell(red, 3, RED);
  await expect.poll(() => its.told().length).toBe(2);
  const green = await its.begin('green');
  // Its begin is no news when its end is known already.
  await its.tell(green, 0, begin(its.pull) + GREEN);
  await expect.poll(() => its.comments()[0]?.says).toBe(`run.passed ${green}`);
  const { pull, repository, owner } = its;
  const same = { repository, id: 'rosa-renews', pull, project: `${owner.account}/shop` };
  const [{ number: comment }, ...others] = its.comments();
  expect(others).toEqual([]);
  expect(its.told()).toEqual([
    { ...same, run: red, type: 'run.started' },
    { ...same, run: red, type: 'run.failed', kept: { comment } },
    { ...same, run: green, type: 'run.passed', kept: { comment } },
  ]);
});

test('one is told at a time, then only the newest, and nothing old after it', async ({ server, person, request }) => {
  const its = await shop(server, person, request, 'rosa-orders');
  const slow = join(server.folder, 'slow');
  const [old, between, newest] = [await its.begin('old'), await its.begin('between'), await its.begin('newest')];
  writeFileSync(slow, '');
  // Where a server only goes on while it answers, this answer waits for the service.
  const first = its.tell(old, 0, begin(its.pull));
  try {
    await expect.poll(() => its.told().length).toBe(1);
    await its.tell(between, 0, begin(its.pull) + RED);
    await its.tell(newest, 0, begin(its.pull) + GREEN);
    expect(its.told().map(({ run }) => run)).toEqual([old]);
  } finally {
    rmSync(slow);
  }
  await first;
  await expect.poll(() => its.comments()[0]?.says, { timeout: 20_000 }).toBe(`run.passed ${newest}`);
  await its.tell(old, 3, RED);
  const last = await its.begin('last');
  await its.tell(last, 0, begin(its.pull) + RED);
  await expect.poll(() => its.comments()[0]?.says).toBe(`run.failed ${last}`);
  expect(its.told().map(({ run }) => run)).toEqual([old, newest, last]);
  expect(its.comments().length).toBe(1);
});

test('what got lost is told again without a second comment, and what is refused is not', async ({ server, person, request }) => {
  test.setTimeout(90_000);
  const its = await shop(server, person, request, 'rosa-loses');
  answers(server, 'lost');
  const lost = await its.begin('lost');
  await its.tell(lost, 0, begin(its.pull) + RED);
  await expect.poll(() => its.told().length, { timeout: 40_000 }).toBe(2);
  await expect.poll(() => its.comments()).toMatchObject([{ says: `run.failed ${lost}` }]);
  expect(its.told().map(told => [told.run, 'kept' in told])).toEqual([[lost, false], [lost, false]]);

  answers(server, 'invalid');
  const refused = await its.begin('refused');
  await its.tell(refused, 0, begin(its.pull) + RED);
  await expect.poll(() => its.told().length).toBe(3);
  // Longer than it waits before it tries again.
  await new Promise(resolve => setTimeout(resolve, 17_000));
  expect(its.told().length).toBe(3);
  expect(its.comments()).toMatchObject([{ says: `run.failed ${lost}` }]);
});

test('only a job tells a pull request, in its own repository, for as long as that is allowed', async ({ server, person, request }) => {
  const its = await shop(server, person, request, 'rosa-proves');
  const { owner } = its;
  const { key } = (await owner.ask('POST', `/accounts/${owner.account}/keys`, { name: 'CI', project: 'shop' })).body;
  const by = await its.begin('with a key', key);
  await its.tell(by, 0, begin(its.pull) + RED, key);
  for (const pull of ['https://git.example/others/shop/pull/7', `https://git.example/${its.repository}-2/pull/7`, `https://git.example/${its.repository}/../../others/shop/pull/7`, 'pull/7']) {
    await its.tell(await its.begin(pull), 0, begin(pull) + RED);
  }
  const own = await its.begin('own');
  await its.tell(own, 0, begin(its.pull) + RED);
  await expect.poll(() => its.told().map(({ run }) => run)).toEqual([own]);

  answers(server, 'internal');
  const late = await its.begin('late');
  await its.tell(late, 0, begin(its.pull) + GREEN);
  await expect.poll(() => its.told().length).toBe(2);
  expect((await owner.ask('DELETE', `/accounts/${owner.account}/repositories/${its.repository}`)).status).toBe(200);
  await new Promise(resolve => setTimeout(resolve, 17_000));
  expect(its.told().length).toBe(2);
  expect(its.comments()).toMatchObject([{ says: `run.failed ${own}` }]);
});

test('a run that somebody stops or that goes silent is told too', async ({ server, person, request }) => {
  test.setTimeout(120_000);
  const its = await shop(server, person, request, 'rosa-stops');
  const stopped = await its.begin('stopped');
  await its.tell(stopped, 0, begin(its.pull));
  const silent = await its.begin('silent');
  await its.tell(silent, 0, begin(its.pull.replace('/7', '/8')));
  await expect.poll(() => its.told().length).toBe(2);
  expect((await its.owner.ask('POST', `/runs/${stopped}/stop`)).status).toBe(200);
  const says = () => its.comments().map(comment => comment.says).sort();
  await expect.poll(says).toEqual([`run.started ${silent}`, `run.stopped ${stopped}`]);
  await expect.poll(says, { timeout: 80_000 }).toEqual([`run.stopped ${silent}`, `run.stopped ${stopped}`].sort());
});
