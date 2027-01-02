// Runs that `everytest check` sends with a key: what arrives, what must not, who may see it, and what is gone afterwards.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { join, resolve } from 'node:path';
import { Project } from '../project';
import { ask } from './aws';
import { Follower } from './follow.mjs';
import { type Server, type Somebody, bring, enter, expect, onDisk, serve, test as base } from './team';

const TYPED = 'marked horse 4711';
/** What such pictures begin with. */
const [PNG, JPEG] = ['89504e470d0a1a0a', 'ffd8ffe0'].map(bytes => Buffer.from(bytes, 'hex'));

const test = base.extend<{ project: Project }>({
  project: async ({ terminal }, use) => {
    const project = new Project(terminal);
    // Without these a run on a CI machine would say who started it there.
    for (const name of ['GITHUB_ACTIONS', 'GITLAB_CI', 'CLAUDECODE', 'CURSOR_AGENT', 'GEMINI_CLI', 'GITHUB_ACTOR']) project.env[name] = null;
    await use(project);
    await project.run([process.env.EVERYTEST_UNDER_TEST!, 'stop', '--all']);
    // Windows may take seconds to clear away what was stopped in there.
    rmSync(project.directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  },
});

const SHOP = `import { test } from 'everytest';
test('opens', async ({ page }) => { await page.setContent('<h1>Shop</h1>'); });
for (const name of ['pays', 'pays again']) test(name, async ({ page }) => {
  await page.setContent('<h1>Check out</h1><input type="password" aria-label="Password"><button>Place your order</button>');
  await page.getByLabel('Password').fill(process.env.TYPED!);
  await page.evaluate(typed => { document.title = typed; }, process.env.TYPED!);
  await page.getByRole('button', { name: 'Place order' }).click({ timeout: 300 });
});
`;

/** A project of this account, and a key for it. */
async function keyFor(somebody: Somebody, account: string, id: string): Promise<string> {
  expect((await somebody.ask('POST', `/accounts/${account}/projects`, { id })).status).toBe(200);
  const made = await somebody.ask('POST', `/accounts/${account}/keys`, { name: `CI of ${id}`, project: id });
  expect(made.status).toBe(200);
  return made.body.key;
}

/** Asks as the command does, with a key. */
async function send(server: Server, key: string, method: string, path: string, data?: string | Buffer) {
  const answer = await fetch(`${server.address}/v1${path}`, { method, headers: { authorization: `Bearer ${key}` }, body: data as any });
  return { status: answer.status, body: await answer.json() };
}

const lines = (...events: object[]) => events.map(event => `${JSON.stringify(event)}\n`).join('');
const found = (...ids: string[]) =>
  ({ event: 'found', tests: ids.map(id => ({ id, project: '', file: 'a.spec.ts', line: 1, titles: [id], plugins: [] })) });
const began = (test: string) => ({ event: 'began', test, attempt: 0, carries_on: false, at: 0, worker: 0 });
const ended = (test: string, error?: string) =>
  ({ event: 'ended', test, status: error ? 'failed' : 'passed', duration: 5, kept: false, errors: error ? [{ message: error }] : [], page_errors: [] });
const finished = (passed: boolean) => ({ event: 'finished', passed, duration: 9 });

async function begin(server: Server, key: string, id: string, more: object = {}): Promise<string> {
  const begun = await send(server, key, 'POST', '/runs', JSON.stringify({ id, branch: 'main', person: 'Rosa', ...more }));
  expect(begun.status, begun.body.error).toBe(200);
  return begun.body.id;
}

/** A run of made-up tests, and what became of each. */
async function ran(server: Server, key: string, id: string, tests: Record<string, string | undefined>, more: object = {}) {
  const run = await begin(server, key, id, more);
  const each = Object.entries(tests).flatMap(([test, error]) => [began(test), ended(test, error)]);
  const text = lines(found(...Object.keys(tests)), ...each, finished(!Object.values(tests).some(Boolean)));
  expect(await send(server, key, 'POST', `/runs/${run}/events?from=0`, text)).toMatchObject({ status: 200 });
  return run;
}

test('a picture that is too large for the server is named, and stays on disk', async ({ server, person, request, project }) => {
  const rosa = await enter(server, person, request, 'rosa-picture');
  const key = await keyFor(rosa, rosa.account, 'shop');
  project.write({
    'a.spec.ts': `import { test } from 'everytest';
test.use({ viewport: { width: 2420, height: 2700 } });
test('fails', async ({ page }) => {
  await page.setContent('<canvas width="2400" height="2600"></canvas>');
  await page.evaluate(() => {
    const context = document.querySelector('canvas').getContext('2d');
    const noise = context.createImageData(2400, 2600);
    for (let i = 0; i < noise.data.length; i++) noise.data[i] = i % 4 === 3 ? 255 : Math.random() * 256;
    context.putImageData(noise, 0, 0);
  });
  throw new Error('on purpose');
});
`,
  });
  const { stderr } = await project.run([process.env.EVERYTEST_UNDER_TEST!, 'check'], { CI: '1', EVERYTEST_KEY: key, EVERYTEST_SERVER: server.address });
  expect(stderr).toMatch(/This run: \S+\/runs\/r_/);
  const file = /! a picture is over 4 MB, so the server does not have it: (\S+)/.exec(stderr)?.[1];
  expect(file, stderr).toBeTruthy();
  expect(readFileSync(resolve(project.directory, file!)).length).toBeGreaterThan(4 << 20);
});

test('a run with a key is on the server as it is on disk, without passwords and names of folders', async ({ server, person, request, project }) => {
  const rosa = await enter(server, person, request, 'rosa-runs');
  const key = await keyFor(rosa, rosa.account, 'shop');
  project.write({ 'shop.spec.ts': SHOP });
  // On a CI machine nothing is kept on disk otherwise.
  const env = { CI: '1', EVERYTEST_KEY: key, EVERYTEST_SERVER: server.address, TYPED };
  const { exitCode, stderr } = await project.run([process.env.EVERYTEST_UNDER_TEST!, 'check'], env);
  expect(exitCode).toBe(1);
  const id = /This run: \S+\/runs\/(r_[\w-]{22})\n/.exec(stderr)?.[1];
  expect(id, stderr).toBeTruthy();

  const { status, body: run } = await rosa.ask('GET', `/runs/${id}`);
  expect(status).toBe(200);
  expect(run).toMatchObject({ id, number: 1, account: rosa.account, project: 'shop', state: 'failed', tests: 3, done: 3, failed: 2, by: { name: 'CI', kind: 'ci' } });
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/runs`)).body).toEqual({ runs: [run], more: false });

  const authorization = `Bearer ${rosa.token}`;
  const got = await request.get(`${server.address}/v1/runs/${id}/events?from=0`, { headers: { authorization } });
  const there = (await got.text()).split('\n');
  const [folder] = readdirSync(project.at('.everytest/runs')).filter(name => name !== '.gitignore');
  const here = project.read(`.everytest/runs/${folder}/events.jsonl`).split('\n');
  expect(there.slice(1)).toEqual(here.slice(1));
  expect(JSON.parse(there[0])).toMatchObject({ event: 'run', id: JSON.parse(here[0]).id, root: '' });
  expect(JSON.parse(there[0]).machine).toBeUndefined();
  const last = await request.get(`${server.address}/v1/runs/${id}/events?from=${here.length - 2}`, { headers: { authorization } });
  expect(await last.text()).toBe(`${here.at(-2)}\n`);

  const pictures = readdirSync(project.at(`.everytest/runs/${folder}/pictures`));
  expect(pictures.length).toBeGreaterThan(0);
  for (const name of pictures) {
    const picture = await request.get(`${server.address}/v1/runs/${id}/pictures/${name}`, { headers: { authorization } });
    expect(picture.status()).toBe(200);
    expect(picture.headers()['content-type']).toMatch(/^image\/(png|jpeg)$/);
    expect((await picture.body()).toString('base64')).toBe(readFileSync(project.at(`.everytest/runs/${folder}/pictures/${name}`), 'base64'));
  }

  // It was typed, and shown in the title of the page.
  expect(there.join('\n')).toContain('•••');
  expect(onDisk(server)).toContain('Place order');
  for (const secret of [TYPED, key, project.directory]) expect(onDisk(server)).not.toContain(secret);

  const { body: fixes } = await rosa.ask('GET', `/accounts/${rosa.account}/fixes`);
  expect(fixes).toMatchObject({ tests: 3, failing: 2, projects: [{ id: 'shop', tests: 3, failing: 2 }] });
  expect(fixes.fixes).toHaveLength(1);
  expect(fixes.fixes[0]).toMatchObject({ project: 'shop', run: id, titles: ['pays'], file: 'shop.spec.ts', line: 3, step: expect.any(Number), tests: 2, since: run.started });
  expect(fixes.fixes[0].title).toContain('Place order');
  expect(fixes.fixes[0].similar[0]).toContain('Place your order');
  expect(pictures).toContain(fixes.fixes[0].picture);
});

test('a test that waited and is carried on with stays in its run', async ({ server, person, request, project }) => {
  const rosa = await enter(server, person, request, 'rosa-carries-on');
  const env = { EVERYTEST_KEY: await keyFor(rosa, rosa.account, 'shop'), EVERYTEST_SERVER: server.address };
  project.write({ 'a.spec.ts': `import { test, expect } from 'everytest';\ntest('a', async ({ page }) => {\n  await page.setContent('<b>1</b>');\n  await expect(page.locator('b')).toHaveText('2', { timeout: 200 });\n});\n` });
  const command = [process.env.EVERYTEST_UNDER_TEST!, 'check', '--continue=always'];
  const first = await project.run(command, env);
  expect(first.exitCode, first.said).toBe(1);
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/runs`)).body.runs).toMatchObject([{ state: 'failed', tests: 1, done: 1, failed: 1 }]);
  project.edit('a.spec.ts', "toHaveText('2'", "toHaveText('1'");
  const second = await project.run(command, env);
  expect(second.stdout).toContain('Carried on');
  expect(second.exitCode, second.said).toBe(0);
  const { runs } = (await rosa.ask('GET', `/accounts/${rosa.account}/runs`)).body;
  expect(runs).toHaveLength(1);
  expect(runs[0]).toMatchObject({ number: 1, state: 'passed', tests: 1, done: 1, failed: 0 });
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/fixes`)).body).toMatchObject({ failing: 0, fixes: [] });
});

for (const where of ['session', 'no-session']) test(`a run is seen while it goes on, and ends when somebody stops it: ${where}`, async ({ server, person, request, project }) => {
  const rosa = await enter(server, person, request, `rosa-live-${where}`);
  const env = { EVERYTEST_KEY: await keyFor(rosa, rosa.account, 'shop'), EVERYTEST_SERVER: server.address };
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('waits', async () => { await new Promise(done => setTimeout(done, 25_000)); });\n" });
  const checking = project.run([process.env.EVERYTEST_UNDER_TEST!, 'check', ...(where === 'session' ? [] : ['--no-session'])], env);
  const run = async () => (await rosa.ask('GET', `/accounts/${rosa.account}/runs`)).body.runs[0];
  await expect.poll(run, { timeout: 15_000 }).toMatchObject({ state: 'running', tests: 1, done: 0 });
  expect((await rosa.ask('POST', `/runs/${(await run()).id}/stop`)).status).toBe(200);
  const { exitCode, said } = await checking;
  expect(exitCode, said).toBe(1);
  expect(said).toContain('somebody stopped this run on its page');
  expect(await run()).toMatchObject({ state: 'stopped', done: 0 });
});

// What AWS Lambda says in place of the server.
for (const [what, status, said] of [
  ['is crowded', 429, '{"Message":"Rate Exceeded."}'],
  ['crashes', 200, '{"errorType":"Runtime.ExitError","errorMessage":"Runtime exited with error: exit status 1"}'],
] as const) test(`a run arrives whole when the server ${what} for a moment`, async ({ server, person, project, request }) => {
  const rosa = await enter(server, person, request, `rosa-${status}`);
  let turnedAway = 0;
  const door = createServer(async (asked, answer) => {
    if (asked.url!.includes('/events') && turnedAway < 3) {
      turnedAway++;
      asked.resume();
      return answer.writeHead(status).end(said);
    }
    const parts: Buffer[] = [];
    for await (const part of asked) parts.push(part);
    const { host, connection, 'content-length': _, ...headers } = asked.headers as Record<string, string>;
    const got = await fetch(server.address + asked.url, { method: asked.method, headers, body: parts.length ? Buffer.concat(parts) : undefined });
    answer.writeHead(got.status, { 'content-type': got.headers.get('content-type') ?? 'text/plain' }).end(await got.text());
  });
  await new Promise<void>(resolve => door.listen(0, '127.0.0.1', resolve));
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n" });
  const env = { EVERYTEST_KEY: await keyFor(rosa, rosa.account, 'shop'), EVERYTEST_SERVER: `http://127.0.0.1:${(door.address() as AddressInfo).port}` };
  const run = await project.run([process.env.EVERYTEST_UNDER_TEST!, 'check'], env);
  door.close();
  expect(run.exitCode, run.said).toBe(0);
  expect(turnedAway).toBe(3);
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/runs`)).body.runs, run.said).toMatchObject([{ state: 'passed', tests: 1, done: 1 }]);
});

test('tests that are found again are counted once, also while they run', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-again');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const run = await ran(server, key, 'a1', { a: 'broken', b: undefined });
  const now = async () => (await rosa.ask('GET', `/runs/${run}`)).body;
  const add = (from: number, ...events: object[]) => send(server, key, 'POST', `/runs/${run}/events?from=${from}`, lines(...events));
  await add(6, found('a', 'c'), { ...began('a'), carries_on: true });
  expect(await now()).toMatchObject({ state: 'running', tests: 3, done: 1, failed: 0 });
  await add(8, ended('a', 'broken'), finished(false));
  expect(await now()).toMatchObject({ state: 'failed', tests: 3, done: 2, failed: 1 });
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/fixes`)).body.fixes).toMatchObject([{ test: 'a', tests: 1 }]);
});

test('a command that waits for its server says so, and sends the run when it is back', async ({ person, request, project }) => {
  const own = await serve('server');
  try {
    const rosa = await enter(own, person, request, 'rosa');
    const key = await keyFor(rosa, rosa.account, 'shop');
    await own.stop();
    project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n" });
    const checked = project.run([process.env.EVERYTEST_UNDER_TEST!, 'check', '--no-session'], { EVERYTEST_KEY: key, EVERYTEST_SERVER: own.address });
    await new Promise(over => setTimeout(over, 3_000));
    await own.start();
    const { exitCode, stderr } = await checked;
    expect(exitCode).toBe(0);
    expect(stderr).toMatch(/The server does not take this run yet: cannot reach .*refused.*Trying on for up to 60 s/);
    expect(stderr).toContain('This run: ');
  } finally {
    await own.end();
  }
});

test('no trouble with the server makes a test fail', async ({ server, person, request, project }) => {
  const rosa = await enter(server, person, request, 'rosa-trouble');
  const key = await keyFor(rosa, rosa.account, 'shop');
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n" });
  const check = (env: Record<string, string>, ...more: string[]) =>
    project.run([process.env.EVERYTEST_UNDER_TEST!, 'check', '--no-session', ...more], { XDG_CONFIG_HOME: project.at('config'), HOME: project.directory, ...env });
  const wrong = await check({ EVERYTEST_KEY: `${key}x`, EVERYTEST_SERVER: server.address });
  expect(wrong.exitCode, wrong.said).toBe(0);
  expect(wrong.stderr).toContain('! the server does not have all of this run');
  expect(wrong.stderr).toContain('withdrawn');
  const nowhere = await check({ EVERYTEST_KEY: key });
  expect(nowhere.exitCode, nowhere.said).toBe(0);
  expect(nowhere.stderr).toContain('--server');
  const keyless = await check({ EVERYTEST_SERVER: server.address });
  expect(keyless.exitCode, keyless.said).toBe(0);
  expect(keyless.stderr).toContain(`! this run is not sent to ${server.address}, as EVERYTEST_KEY is not set: the page \`Projects and keys\` of the server makes one`);
  // Whoever wants nothing kept wants nothing sent either.
  expect((await check({ EVERYTEST_SERVER: server.address }, '--record', 'false')).stderr).not.toContain('is not sent');
  const unkept = await check({ EVERYTEST_KEY: key, EVERYTEST_SERVER: server.address }, '--record', 'false');
  expect(unkept.exitCode, unkept.said).toBe(0);
  expect(unkept.stderr).not.toContain('This run');
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/runs`)).body.runs).toEqual([]);
});

test('lines are taken once and in order, and only from a key of that project', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-lines');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const other = await keyFor(rosa, rosa.account, 'office');
  const run = await begin(server, key, 'a1');
  const events = `/runs/${run}/events?from=`;
  const first = lines(found('a', 'b'), began('a'));
  expect((await send(server, key, 'POST', `${events}0`, first)).body).toEqual({ lines: 2, state: 'running' });
  // The answer got lost, so it comes again.
  expect((await send(server, key, 'POST', `${events}0`, first)).body).toEqual({ lines: 2, state: 'running' });
  expect((await send(server, key, 'POST', `${events}5`, lines(ended('a')))).body).toEqual({ lines: 2, state: 'running' });
  expect((await rosa.ask('GET', `/runs/${run}`)).body).toMatchObject({ state: 'running', tests: 2, done: 0 });
  // The same run again goes on where it was.
  expect((await send(server, key, 'POST', '/runs', JSON.stringify({ id: 'a1' }))).body).toMatchObject({ id: run, lines: 2 });

  for (const text of ['no event\n', '{"a":1}\n', JSON.stringify(ended('a'))]) expect((await send(server, key, 'POST', `${events}2`, text)).status).toBe(400);
  for (const [name, bytes] of [['1.png', Buffer.from('<script>')], ['1.html', PNG], ['..%2F1.png', PNG], ['1.jpg', PNG], ['1.png', JPEG], ['1.png', PNG.subarray(0, 4)]] as const) {
    expect((await send(server, key, 'PUT', `/runs/${run}/pictures/${name}`, bytes)).status, name).toBe(400);
  }
  expect((await send(server, other, 'POST', `${events}2`, lines(ended('a')))).status).toBe(404);
  expect((await send(server, other, 'PUT', `/runs/${run}/pictures/1.png`, PNG)).status).toBe(404);
  expect((await send(server, key, 'GET', `/runs/${run}`)).status).toBe(200);

  const { body: keys } = await rosa.ask('GET', `/accounts/${rosa.account}/keys`);
  expect((await rosa.ask('DELETE', `/accounts/${rosa.account}/keys/${keys.find(key => key.project === 'shop').id}`)).status).toBe(200);
  expect((await send(server, key, 'POST', `${events}2`, lines(ended('a')))).status).toBe(401);
  expect((await rosa.ask('GET', `/runs/${run}`)).body).toMatchObject({ done: 0 });
});

test('whoever follows a run gets its events as they come', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-follows');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const run = await begin(server, key, 'a1');
  await send(server, key, 'POST', `/runs/${run}/events?from=0`, lines(found('a'), began('a')));
  const follower = new Follower(`${server.address}/v1/runs/${run}`, 1, rosa.token);
  await expect.poll(() => follower.said()).toEqual({ text: lines(began('a')), ended: false });
  await send(server, key, 'POST', `/runs/${run}/events?from=2`, lines(ended('a')));
  await expect.poll(() => follower.said()).toEqual({ text: lines(began('a'), ended('a')), ended: false });
  await send(server, key, 'POST', `/runs/${run}/events?from=3`, lines(finished(true)));
  await expect.poll(() => follower.said()).toEqual({ text: lines(began('a'), ended('a'), finished(true)), ended: true });
});

test('a test that is set aside, or fails as it says it should, is nothing to fix', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-aside');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const run = await begin(server, key, 'a1');
  const told = (test: string, more: object) => [began(test), { ...ended(test, 'no'), is_failure: false, ...more }];
  const story = [found('aside', 'meant', 'broken'), ...told('aside', { is_aside: true }), ...told('meant', {}), ...told('broken', { is_failure: true })];
  const add = (from: number, ...events: object[]) => send(server, key, 'POST', `/runs/${run}/events?from=${from}`, lines(...events));
  expect((await add(0, ...story)).status).toBe(200);
  expect((await rosa.ask('GET', `/runs/${run}`)).body).toMatchObject({ done: 3, failed: 1 });
  expect((await add(story.length, finished(false))).status).toBe(200);
  expect((await rosa.ask('GET', `/runs/${run}`)).body).toMatchObject({ done: 3, failed: 1 });
  const { fixes } = (await rosa.ask('GET', `/accounts/${rosa.account}/fixes`)).body;
  expect(fixes.map((fix: any) => fix.titles)).toEqual([['broken']]);
});

test('what is to fix comes from the newest run of a branch', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-fixes');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const fixes = async () => (await rosa.ask('GET', `/accounts/${rosa.account}/fixes`)).body;
  expect(await fixes()).toEqual({ tests: 0, failing: 0, fixes: [], projects: [] });

  const first = await ran(server, key, 'a1', { a: 'no button after 300ms', b: 'no button after 1.2s', c: 'other', d: undefined });
  const { started } = (await rosa.ask('GET', `/runs/${first}`)).body;
  expect(await fixes()).toMatchObject({ tests: 4, failing: 3, fixes: [{ test: 'a', tests: 2, since: started }, { test: 'c', tests: 1, since: started }] });

  // The reason stays, so it is as old as it was. What is new is not.
  const second = await ran(server, key, 'a2', { a: 'no button after 5000ms', c: undefined, d: 'new' });
  const now = await fixes();
  expect(now).toMatchObject({ tests: 3, failing: 2, fixes: [{ run: second, test: 'a', since: started }, { run: second, test: 'd' }] });
  expect(now.fixes[1].since).toBeGreaterThan(started);

  // An agent tries it on this branch, and somebody works on another.
  const third = await begin(server, key, 'a3', { agent: 'Claude Code' });
  await begin(server, key, 'a4', { branch: 'other' });
  expect((await fixes()).fixes[0].again).toMatchObject({ run: third, by: { name: 'Claude Code', kind: 'agent' } });
  await ran(server, key, 'a3', { a: undefined, d: undefined });
  expect(await fixes()).toMatchObject({ tests: 2, failing: 0, fixes: [] });

  const { body } = await rosa.ask('GET', `/accounts/${rosa.account}/runs?limit=2`);
  expect(body).toMatchObject({ more: true, runs: [{ number: 4, branch: 'other', state: 'running' }, { number: 3 }] });
  const rest = await rosa.ask('GET', `/accounts/${rosa.account}/runs?limit=2&before=${body.next}`);
  expect(rest.body).toMatchObject({ more: false, runs: [{ number: 2 }, { number: 1 }] });
  expect(rest.body.next).toBeUndefined();
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/runs?project=office`)).body).toEqual({ runs: [], more: false });
});

test('a run has what its commit says, and how many tests were skipped', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-says');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const run = await begin(server, key, 'a1', { commit: 'a41c9e2', message: 'Say what the button does' });
  const about = async () => (await rosa.ask('GET', `/runs/${run}`)).body;
  const skipped = { ...ended('b'), status: 'skipped' };
  await send(server, key, 'POST', `/runs/${run}/events?from=0`, lines(found('a', 'b'), began('a'), ended('a', 'broken'), began('b'), skipped));
  const said = { message: 'Say what the button does', tests: 2, done: 2, failed: 1, skipped: 1 };
  expect(await about()).toMatchObject({ ...said, state: 'running' });
  await send(server, key, 'POST', `/runs/${run}/events?from=5`, lines(finished(false)));
  expect(await about()).toMatchObject({ ...said, state: 'failed' });
});

test('how each test went in the last runs, by branch, and no more once they are removed', async ({ server, person, request }) => {
  const [rosa, eve] = [await enter(server, person, request, 'rosa-times'), await enter(server, person, request, 'eve-times')];
  const key = await keyFor(rosa, rosa.account, 'shop');
  const look = (query: string) => rosa.ask('GET', `/accounts/${rosa.account}/tests?${query}`);
  expect((await look('project=shop')).body).toEqual({ runs: [], tests: [] });

  const oldest = await ran(server, key, 'a', { gone: undefined, a: undefined });
  const second = await begin(server, key, 'b');
  const events = [found('a', 'b', 'c'), began('a'), ended('a', 'late\nand more'), { ...began('a'), attempt: 1 }, ended('a'), began('b'), { ...ended('b'), status: 'skipped' }, finished(true)];
  expect((await send(server, key, 'POST', `/runs/${second}/events?from=0`, lines(...events))).status).toBe(200);
  const newest = await ran(server, key, 'c', { b: undefined, a: 'too slow' });
  await ran(server, key, 'd', { a: undefined }, { branch: 'cart' });
  // One that goes on says nothing yet.
  await begin(server, key, 'e');

  const { body } = await look('project=shop&branch=main');
  expect(body.runs).toMatchObject([{ id: newest, number: 3 }, { id: second, number: 2 }, { id: oldest, number: 1 }]);
  const named = (test: string) => ({ test, project: '', file: 'a.spec.ts', line: 1, titles: [test] });
  const passed = { verdict: 'passed', duration: 5 };
  expect(body.tests).toEqual([
    { ...named('b'), runs: [passed, { verdict: 'skipped', duration: 5 }, null] },
    { ...named('a'), runs: [{ verdict: 'failed', duration: 5, error: 'too slow' }, { verdict: 'flaky', duration: 5, error: 'late' }, passed] },
    { ...named('c'), runs: [null, { verdict: 'not-run' }, null] },
    { ...named('gone'), runs: [null, null, passed] },
  ]);
  expect((await look('project=shop')).body.runs).toHaveLength(4);
  expect((await look('project=shop&branch=main&test=a&runs=2')).body.tests).toMatchObject([{ test: 'a', runs: [{ verdict: 'failed' }, { verdict: 'flaky' }] }]);
  expect((await send(server, key, 'GET', `/accounts/${rosa.account}/tests`)).body.runs).toHaveLength(4);

  expect(await look('')).toMatchObject({ status: 400, body: { error: expect.stringContaining('project') } });
  expect((await eve.ask('GET', `/accounts/${rosa.account}/tests?project=shop`)).status).toBe(404);
  expect((await rosa.ask('DELETE', `/runs/${newest}`)).status).toBe(200);
  expect((await look('project=shop&branch=main')).body.runs).toMatchObject([{ id: second }, { id: oldest }]);
});

test('events and failures that are too large for an entry are there as they came, and gone with their run', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-large');
  const key = await keyFor(rosa, 'rosa-large', 'shop');
  const names = Array.from({ length: 300 }, (_, number) => `test ${number}`);
  const errors = Object.fromEntries(names.map(name => [name, `large-mark ${name} ${'x'.repeat(2000)}`]));
  const run = await ran(server, key, 'large', errors);
  const events = await request.get(`${server.address}/v1/runs/${run}/events?from=1`, { headers: { authorization: `Bearer ${rosa.token}` } });
  expect((await events.text()).split('\n')).toHaveLength(602);
  const { body } = await rosa.ask('GET', '/accounts/rosa-large/fixes');
  expect(body.fixes).toHaveLength(300);
  expect(body.fixes.map((fix: { error: string }) => fix.error).sort()).toEqual(Object.values(errors).sort());
  expect((await rosa.ask('DELETE', `/runs/${run}`)).status).toBe(200);
  expect(onDisk(server)).not.toContain('large-mark');
});

test('what is left of a run whose removal broke off goes when the server starts again', async ({ shape, person, request }) => {
  test.skip(shape === 'aws', 'it changes the file of SQLite');
  const own = await serve(shape);
  try {
    const rosa = await enter(own, person, request, 'rosa');
    const key = await keyFor(rosa, 'rosa', 'shop');
    const run = await ran(own, key, 'broken-off', { pays: 'broken-off-mark' });
    const change = (sql: string) =>
      execFileSync('node', ['-e', "new (require('node:sqlite').DatabaseSync)(process.argv[1]).exec('PRAGMA busy_timeout = 5000; ' + process.argv[2])", join(own.folder, 'everytest.db'), sql]);
    // It ends as if the server did, after the run itself and before its events.
    change("CREATE TRIGGER broken BEFORE DELETE ON entries WHEN old.key LIKE 'events/%' BEGIN SELECT RAISE(ABORT, 'broken off'); END");
    expect((await rosa.ask('DELETE', `/runs/${run}`)).status).toBe(500);
    await own.stop();
    change('DROP TRIGGER broken');
    expect(onDisk(own)).toContain('broken-off-mark');
    await own.start();
    if (shape === 'calls') await request.post(`${own.address}/v1/clock`);
    await expect.poll(() => onDisk(own)).not.toContain('broken-off-mark');
  } finally {
    await own.end();
  }
});

test('what the server keeps gets smaller when runs are deleted', async ({ shape, person, request }) => {
  const own = await serve(shape);
  try {
    const rosa = await enter(own, person, request, 'rosa');
    const key = await keyFor(rosa, 'rosa', 'shop');
    const run = await begin(own, key, 'a');
    for (const number of [1, 2, 3]) expect((await send(own, key, 'PUT', `/runs/${run}/pictures/${number}.png`, Buffer.concat([PNG, Buffer.alloc(3 << 20, 1)]))).status).toBe(200);
    // The file with what is beside it.
    const inFile = () => readdirSync(own.folder).filter(name => name.startsWith('everytest.db')).reduce((sum, name) => sum + (statSync(join(own.folder, name), { throwIfNoEntry: false })?.size ?? 0), 0);
    const [, bucket] = readFileSync(join(own.folder, 'server.yml'), 'utf8').match(/bucket: ([^,]+)/) ?? [];
    const inBucket = async () => [...(await ask('s3', 'GET', `/${bucket}?list-type=2`)).matchAll(/<Size>(\d+)</g)].reduce((sum, [, size]) => sum + Number(size), 0);
    const size = shape === 'aws' ? inBucket : inFile;
    await expect.poll(size).toBeGreaterThan(8 << 20);
    expect((await rosa.ask('DELETE', `/runs/${run}`)).status).toBe(200);
    await expect.poll(size).toBeLessThan(1 << 20);
  } finally {
    await own.end();
  }
});

/** Puts a disk of 400 MB at `folder`, and answers how to take it away. */
function disk(folder: string): () => void {
  mkdirSync(folder);
  if (process.platform === 'darwin') {
    const image = `${folder}.sparseimage`;
    execFileSync('hdiutil', ['create', '-quiet', '-size', '400m', '-type', 'SPARSE', '-fs', 'HFS+', image]);
    execFileSync('hdiutil', ['attach', '-quiet', '-nobrowse', '-mountpoint', folder, image]);
    return () => void execFileSync('hdiutil', ['detach', '-quiet', '-force', folder]);
  }
  execFileSync('sudo', ['-n', 'mount', '-t', 'tmpfs', '-o', 'size=400m,mode=777', 'tmpfs', folder]);
  return () => void execFileSync('sudo', ['-n', 'umount', '-l', folder]);
}

test('a disk that is almost full takes no new runs, and what is there can be deleted', async ({ shape, person, request }) => {
  test.skip(shape === 'aws', 'a table and a bucket have no disk that gets full');
  test.skip(shape === 'calls' || process.platform === 'win32' || (process.platform === 'linux' && !process.env.CI), 'needs a disk of its own');
  const own = await serve(shape);
  await own.stop();
  const folder = join(own.folder, 'disk');
  const away = disk(folder);
  try {
    const config = join(own.folder, 'server.yml');
    writeFileSync(config, readFileSync(config, 'utf8').replace('file: everytest.db', 'file: disk/everytest.db'));
    await own.start();
    const rosa = await enter(own, person, request, 'rosa');
    const key = await keyFor(rosa, 'rosa', 'shop');
    const run = await begin(own, key, 'a');
    const picture = (number: number) => send(own, key, 'PUT', `/runs/${run}/pictures/${number}.png`, PNG);
    const events = (from: number) => send(own, key, 'POST', `/runs/${run}/events?from=${from}`, lines(found('a')));

    const fill = (name: string, size: number) =>
      execFileSync('node', ['-e', 'fs.writeFileSync(process.argv[1], Buffer.alloc(process.argv[2] << 20, 1))', join(folder, name), String(size)]);
    fill('other-1', 200);
    const refused = await send(own, key, 'POST', '/runs', JSON.stringify({ id: 'b' }));
    expect(refused).toMatchObject({ status: 409, body: { error: expect.stringContaining('the disk of this server is almost full') } });
    // One that began goes on.
    expect((await picture(1)).status).toBe(200);
    expect((await events(0)).status).toBe(200);

    fill('other-2', 150);
    expect((await picture(2)).status).toBe(409);
    expect((await events(1)).status).toBe(409);
    expect((await rosa.ask('DELETE', `/runs/${run}`)).status).toBe(200);

    rmSync(join(folder, 'other-1'));
    rmSync(join(folder, 'other-2'));
    await begin(own, key, 'c');
  } finally {
    await own.end().finally(away);
  }
});

test('the largest part that is taken is there as it came', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-largest');
  const key = await keyFor(rosa, 'rosa-largest', 'shop');
  const run = await begin(server, key, 'a');
  // Quotes take the most room, as they are written twice.
  const line = `${JSON.stringify({ event: 'made-up', text: '"'.repeat((1 << 21) - 100) })}\n`;
  expect(line.length).toBeGreaterThan((4 << 20) - 1000);
  expect((await send(server, key, 'POST', `/runs/${run}/events?from=0`, line)).body).toMatchObject({ lines: 1 });
  expect((await send(server, key, 'POST', `/runs/${run}/events?from=1`, '{"event":"finished","passed":true,"duration":9}\n')).status).toBe(200);
  const events = await request.get(`${server.address}/v1/runs/${run}/events?from=0`, { headers: { authorization: `Bearer ${rosa.token}` } });
  expect((await events.text()).startsWith(line)).toBe(true);
});

test('the end of a large run does not wait for each of its parts', async ({ shape, person, request }) => {
  test.skip(shape !== 'server', 'it has files of its own, whose plugin would start with each request');
  const own = await serve(shape, `files: { plugin: ${JSON.stringify(join(__dirname, 'slow.mjs'))} }\n`);
  try {
    const rosa = await enter(own, person, request, 'rosa');
    const key = await keyFor(rosa, 'rosa', 'shop');
    const run = await begin(own, key, 'a');
    const post = (from: number, text: string) => send(own, key, 'POST', `/runs/${run}/events?from=${from}`, text);
    await post(0, lines(found('a'), began('a')));
    // Too large for an entry, each of them.
    const part = `${JSON.stringify({ event: 'made-up', text: 'x'.repeat(70_000) })}\n`;
    for (let at = 0; at < 30; at++) expect((await post(2 + at, part)).status).toBe(200);
    const before = Date.now();
    expect((await post(32, lines(ended('a', 'no button'), finished(false)))).status).toBe(200);
    // One after the other they take 6 s.
    expect(Date.now() - before).toBeLessThan(3000);
    expect((await rosa.ask('GET', `/runs/${run}`)).body).toMatchObject({ state: 'failed', tests: 1, failed: 1 });
  } finally {
    await own.end();
  }
});

test('a storage that ends is started again', async ({ shape, person, request, terminal }) => {
  test.skip(shape === 'calls', 'every request has a new one there');
  const server = await serve(shape);
  const rosa = await enter(server, person, request, 'rosa');
  await terminal.exec(['pkill', '-9', '-P', String((server as any).pid())]);
  await expect.poll(async () => (await rosa.ask('GET', '/me')).status).toBe(200);
  await server.end();
});

test('a key and the command read the runs of its project, and no others', async ({ server, person, request, terminal }) => {
  const rosa = await enter(server, person, request, 'rosa-reads');
  const [key, office] = [await keyFor(rosa, 'rosa-reads', 'shop'), await keyFor(rosa, 'rosa-reads', 'office')];
  const run = await ran(server, key, 'read', { pays: 'the button is \u001b[31mgone', leaves: undefined });
  await ran(server, office, 'other', { a: undefined });
  const get = async (key: string, path: string) => {
    const answer = await request.get(`${server.address}/v1${path}`, { headers: { authorization: `Bearer ${key}` } });
    return { status: answer.status(), text: await answer.text() };
  };
  const list = await get(key, '/accounts/rosa-reads/runs');
  expect(JSON.parse(list.text).runs.map((run: { project: string }) => run.project)).toEqual(['shop']);
  expect((await get(key, '/accounts/rosa-reads/runs?project=office')).status).toBe(403);
  for (const path of [`/runs/${run}`, `/runs/${run}/text`, `/runs/${run}/events?from=0`]) {
    expect([(await get(key, path)).status, (await get(office, path)).status], path).toEqual([200, 404]);
  }
  const show = (address: string, env: object) =>
    terminal.exec([process.env.EVERYTEST_UNDER_TEST!, 'show', address], { env: { HOME: server.folder, XDG_CONFIG_HOME: server.folder, EVERYTEST_KEY: key, ...env } as any });
  const address = `${server.address}/runs/${run}`;
  const { exitCode, stdout, stderr } = await show(address, { EVERYTEST_SERVER: server.address });
  expect(exitCode, stderr).toBe(0);
  expect(stdout).toContain('2 of 2 tests ran, 1 failed');
  expect(stdout).toContain('the button is [31mgone');
  expect(stdout).toContain('again: everytest check ');
  // The key goes nowhere else, whoever wrote the address.
  const elsewhere = await show(address, { EVERYTEST_SERVER: 'https://tests.example.com' });
  expect(elsewhere.exitCode).toBe(1);
  expect(elsewhere.stderr).toContain('nothing here opens');
});

test('files can be somewhere else than all the rest', async ({ shape, person, request }) => {
  const server = await serve(shape, 'files: { plugin: storage, file: files.sqlite }\n');
  const rosa = await enter(server, person, request, 'rosa');
  const key = await keyFor(rosa, 'rosa', 'shop');
  const run = await begin(server, key, 'a');
  const picture = Buffer.concat([PNG, Buffer.from('elsewhere-mark')]);
  expect((await send(server, key, 'PUT', `/runs/${run}/pictures/1.png`, picture)).status).toBe(200);
  const got = await request.get(`${server.address}/v1/runs/${run}/pictures/1.png`, { headers: { authorization: `Bearer ${rosa.token}` } });
  expect(await got.body()).toEqual(picture);
  expect(onDisk(server)).not.toContain('elsewhere-mark');
  await server.end();
});

test('only people of the account see its runs, and only owners remove them', async ({ server, person, request }) => {
  const [rosa, ben, vera, eve] = await Promise.all(['rosa-sees', 'ben-sees', 'vera-sees', 'eve-sees'].map(name => enter(server, person, request, name)));
  expect((await rosa.ask('POST', '/accounts', { id: 'seers', name: 'Seers' })).status).toBe(200);
  await bring(rosa, 'seers', ben, 'ben-sees', 'member');
  await bring(rosa, 'seers', vera, 'vera-sees', 'viewer');
  const key = await keyFor(ben, 'seers', 'shop');
  const run = await ran(server, key, 'a1', { a: 'broken' });
  expect((await send(server, key, 'PUT', `/runs/${run}/pictures/1.png`, PNG)).status).toBe(200);
  const paths = [`/runs/${run}`, `/runs/${run}/events?from=0`, `/runs/${run}/pictures/1.png`, '/accounts/seers/runs', '/accounts/seers/fixes'];
  const status = async (somebody: Somebody | undefined, path: string) => {
    const headers = somebody ? { authorization: `Bearer ${somebody.token}` } : {};
    return (await request.get(`${server.address}/v1${path}`, { headers })).status();
  };
  for (const path of paths) {
    expect([await status(vera, path), await status(eve, path), await status(undefined, path)], path).toEqual([200, 404, 401]);
  }
  for (const [somebody, refused] of [[ben, 403], [vera, 403], [eve, 404]] as const) {
    expect((await somebody.ask('DELETE', `/runs/${run}`)).status).toBe(refused);
  }
  expect((await vera.ask('GET', `/runs/${run}`)).status).toBe(200);
});

test('what is removed is gone, and nothing with the same name gets it back', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-removes');
  expect((await rosa.ask('POST', '/accounts', { id: 'leavers', name: 'Leavers' })).status).toBe(200);
  const runWith = async (key: string, mark: string) => {
    const run = await ran(server, key, mark, { [mark]: `error ${mark}` });
    const picture = Buffer.concat([PNG, Buffer.from(` picture ${mark}`)]);
    expect((await send(server, key, 'PUT', `/runs/${run}/pictures/1.png`, picture)).status).toBe(200);
    expect(onDisk(server)).toContain(`picture ${mark}`);
    expect(onDisk(server)).toContain(`error ${mark}`);
    return run;
  };
  const isGone = async (run: string, mark: string) => {
    expect((await rosa.ask('GET', `/runs/${run}`)).status).toBe(404);
    expect(onDisk(server)).not.toContain(mark);
  };
  const shop = await keyFor(rosa, 'leavers', 'shop');
  const office = await keyFor(rosa, 'leavers', 'office');
  const one = await runWith(shop, 'mark-one');
  const two = await runWith(shop, 'mark-two');
  const three = await runWith(office, 'mark-three');

  expect((await rosa.ask('DELETE', `/runs/${one}`)).status).toBe(200);
  await isGone(one, 'mark-one');
  expect((await rosa.ask('GET', `/runs/${two}`)).status).toBe(200);

  expect((await rosa.ask('DELETE', '/accounts/leavers/projects/shop')).status).toBe(200);
  await isGone(two, 'mark-two');
  expect((await rosa.ask('GET', `/runs/${three}`)).status).toBe(200);
  await keyFor(rosa, 'leavers', 'shop');
  expect((await rosa.ask('GET', '/accounts/leavers/runs?project=shop')).body.runs).toEqual([]);

  expect((await rosa.ask('DELETE', '/accounts/leavers')).status).toBe(200);
  await isGone(three, 'mark-three');
  expect((await rosa.ask('POST', '/accounts', { id: 'leavers', name: 'Others' })).status).toBe(200);
  expect((await rosa.ask('GET', '/accounts/leavers/runs')).body.runs).toEqual([]);
  const again = await ran(server, await keyFor(rosa, 'leavers', 'shop'), 'new', { a: undefined });
  expect((await rosa.ask('GET', `/runs/${again}`)).body.number).toBe(1);
});

test('nothing is added to a run that somebody stopped, nor with what came from a key that was withdrawn', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-over');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const run = await begin(server, key, 'o1');
  const [events, picture] = [`/runs/${run}/events?from=`, `/runs/${run}/pictures/1.png`];
  const teller = (await send(server, key, 'POST', `/runs/${run}/token`)).body.key;
  expect((await send(server, teller, 'POST', `${events}0`, lines(found('a'), began('a')))).status).toBe(200);
  expect((await send(server, teller, 'PUT', picture, PNG)).status).toBe(200);
  expect((await rosa.ask('POST', `/runs/${run}/stop`)).status).toBe(200);
  for (const secret of [key, teller]) {
    // Its command ends when it hears this.
    const told = await send(server, secret, 'POST', `${events}2`, lines(ended('a'), finished(true)));
    expect(told).toMatchObject({ status: 200, body: { lines: 2, state: 'stopped' } });
    expect((await send(server, secret, 'PUT', picture, PNG)).status).toBe(409);
  }
  expect((await rosa.ask('GET', `/runs/${run}`)).body).toMatchObject({ state: 'stopped', done: 0 });

  const second = await begin(server, key, 'o2');
  const its = (await send(server, key, 'POST', `/runs/${second}/token`)).body.key;
  const { body: keys } = await rosa.ask('GET', `/accounts/${rosa.account}/keys`);
  expect((await rosa.ask('DELETE', `/accounts/${rosa.account}/keys/${keys[0].id}`)).status).toBe(200);
  expect((await send(server, its, 'POST', `/runs/${second}/events?from=0`, lines(found('a')))).status).toBe(401);
  expect((await send(server, its, 'PUT', `/runs/${second}/pictures/1.png`, PNG)).status).toBe(401);
});

test('what is to fix has no name that leads elsewhere, and none without an end', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-names');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const run = await begin(server, key, 'n1');
  const long = 'x'.repeat(100_000);
  const tests = ['a', 'b'].map(id => ({ id, project: '', file: `${long}.spec.ts`, line: 1, titles: [id, ...Array.from({ length: 10 }, () => long)], plugins: [] }));
  const shows = (test: string, file: string) => ({ event: 'screen', test, at: 0, shows: { file } });
  const story = [{ event: 'found', tests }, began('a'), shows('a', '../../accounts/acme/keys'), ended('a', 'one'), began('b'), shows('b', '2.png'), ended('b', 'two')];
  expect(await send(server, key, 'POST', `/runs/${run}/events?from=0`, lines(...story, finished(false)))).toMatchObject({ status: 200 });
  const { fixes } = (await rosa.ask('GET', `/accounts/${rosa.account}/fixes`)).body;
  expect(fixes.map((fix: any) => [fix.titles[0], fix.picture])).toEqual([['a', undefined], ['b', '2.png']]);
  expect(JSON.stringify(fixes).length).toBeLessThan(100_000);
});

test('a run that ends again and again takes what it is allowed to, and not more', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-rounds');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const stored = async () => (await rosa.ask('GET', `/accounts/${rosa.account}/usage`)).body.stored;
  // So many reasons that they are kept in a file of their own.
  const tests = Object.fromEntries(Array.from({ length: 40 }, (_, at) => [`t${at}`, `${'x'.repeat(5000)} ${at}`]));
  const run = await ran(server, key, 'g1', tests);
  const [before, end] = [await stored(), lines(finished(false))];
  let from = 1 + 40 * 2 + 1;
  const again = () => send(server, key, 'POST', `/runs/${run}/events?from=${from++}`, end);
  expect((await again()).status).toBe(200);
  expect((await stored()) - before).toBeGreaterThan(200_000);
  for (let times = 2; times < 100; times++) expect((await again()).status, `${times}`).toBe(200);
  expect(await again()).toMatchObject({ status: 400, body: { error: 'a run can end or begin again 100 times, not more often' } });
});

test('a test of many steps does not keep the server busy', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa-many');
  const key = await keyFor(rosa, rosa.account, 'shop');
  const run = await begin(server, key, 'm1');
  const add = (from: number, ...events: object[]) => send(server, key, 'POST', `/runs/${run}/events?from=${from}`, lines(...events));
  expect((await add(0, found('a'), began('a'))).status).toBe(200);
  // All of them are parts of the first one.
  for (let part = 0; part < 6; part++) {
    const steps = Array.from({ length: 30_000 }, (_, at) => part * 30_000 + at + 1);
    const events = steps.map(step => ({ event: 'step_began', test: 'a', step, parent: step === 1 ? 0 : 1, title: 's', kind: '', start: 0 }));
    expect((await add(2 + part * 30_000, ...events)).status).toBe(200);
  }
  const since = Date.now();
  expect((await add(180_002, ended('a', 'no'), finished(false))).status).toBe(200);
  expect(Date.now() - since).toBeLessThan(5000);
  expect((await rosa.ask('GET', `/runs/${run}`)).body).toMatchObject({ tests: 1, failed: 1 });
});
