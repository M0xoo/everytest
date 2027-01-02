// CI jobs that send runs without a key: they show the token of their CI service, and only repositories that an owner allowed get in.
import { rmSync } from 'node:fs';
import { Project } from '../project';
import { type Server, type Somebody, bring, enter, expect, test as base } from './team';

const everytest = process.env.EVERYTEST_UNDER_TEST!;

const test = base.extend<{ project: Project }>({
  project: async ({ terminal }, use) => {
    const project = new Project(terminal);
    for (const name of ['EVERYTEST_KEY', 'EVERYTEST_ID_TOKEN', 'GITLAB_CI', 'CLAUDECODE', 'CURSOR_AGENT', 'GEMINI_CLI']) project.env[name] = null;
    await use(project);
    rmSync(project.directory, { recursive: true, force: true });
  },
});

/** What a job gets from its CI service. */
async function tokenOf(server: Server, claims: Record<string, string>, audience = server.address): Promise<string> {
  const query = new URLSearchParams({ audience, ...claims });
  const answer = await fetch(`${server.service}/job?${query}`, { headers: { authorization: 'Bearer of-this-job' } });
  return ((await answer.json()) as { value: string }).value;
}

async function show(server: Server, token: string, project: string) {
  const answer = await fetch(`${server.address}/v1/jobs`, { method: 'POST', body: JSON.stringify({ token, project }) });
  return { status: answer.status, body: (await answer.json()) as any };
}

async function use(server: Server, key: string, path = '/key', method = 'GET', body?: string) {
  const answer = await fetch(`${server.address}/v1${path}`, { method, headers: { authorization: `Bearer ${key}` }, body });
  return { status: answer.status, body: (await answer.json()) as any };
}

/** The account of this person with a project, and a repository that is allowed. */
async function allowing(somebody: Somebody, account: string, name: string) {
  expect((await somebody.ask('POST', `/accounts/${account}/projects`, { id: 'shop' })).status).toBe(200);
  expect(await somebody.ask('POST', `/accounts/${account}/repositories`, { name })).toMatchObject({ status: 200, body: { name, way: 'stand-in' } });
}

test('a job of a repository that was allowed on the command line sends its run', async ({ server, person, request, project }) => {
  const mia = await enter(server, person, request, 'mia-ci');
  expect((await mia.ask('POST', '/accounts/mia-ci/projects', { id: 'shop' })).status).toBe(200);
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n" });
  const job = {
    CI: '1',
    GITHUB_ACTIONS: 'true',
    EVERYTEST_SERVER: server.address,
    EVERYTEST_PROJECT: 'mia-ci/shop',
    ACTIONS_ID_TOKEN_REQUEST_URL: `${server.service}/job?repository=Tinmug/shop&repository_id=7`,
    ACTIONS_ID_TOKEN_REQUEST_TOKEN: 'of-this-job',
  };
  const early = await project.run([everytest, 'check'], job);
  expect(early.exitCode, early.said).toBe(0);
  expect(early.stderr).toContain('everytest cloud allow Tinmug/shop --to mia-ci');

  // The same person at their own computer, who is signed in there.
  const allowed = await person('mia-ci').run(['cloud', 'allow', 'Tinmug/shop']);
  expect(allowed.exitCode, allowed.stderr).toBe(0);
  expect(allowed.stdout).toContain('Tinmug/shop');
  const passed = await project.run([everytest, 'check'], job);
  expect(passed.exitCode, passed.said).toBe(0);
  expect(passed.stderr).toMatch(/This run: \S+\/runs\/r_/);
  const { runs } = (await mia.ask('GET', '/accounts/mia-ci/runs')).body;
  expect(runs).toMatchObject([{ project: 'shop', state: 'passed', tests: 1, by: { name: 'GitHub Actions', kind: 'ci' } }]);

  // Others have it in a variable. A pull request from a fork has nothing, and its tests pass all the same.
  const { ACTIONS_ID_TOKEN_REQUEST_URL, ...without } = job;
  const token = await tokenOf(server, { repository: 'tinmug/shop', repository_id: '7' });
  const given = await project.run([everytest, 'check'], { ...without, EVERYTEST_ID_TOKEN: token });
  expect(given.stderr).toContain('This run');
  const fork = await project.run([everytest, 'check'], without);
  expect(fork.exitCode, fork.said).toBe(0);
  expect(fork.stderr).toContain('id-token: write');
  const gitlab = await project.run([everytest, 'check'], { CI: '1', GITLAB_CI: 'true', EVERYTEST_SERVER: server.address, EVERYTEST_PROJECT: 'mia-ci/shop' });
  expect(gitlab.stderr).toContain('EVERYTEST_ID_TOKEN below `id_tokens`');
  const { EVERYTEST_PROJECT, ...nameless } = job;
  expect((await project.run([everytest, 'check'], nameless)).stderr).toContain('as EVERYTEST_PROJECT is not set: the project that gets it');
});

test('the command shows which repositories are allowed, and takes that back', async ({ server, person, request }) => {
  const mia = await enter(server, person, request, 'mia-lists');
  const cloud = (...rest: string[]) => person('mia-lists').run(['cloud', ...rest]);
  expect((await cloud('allowed')).stdout).toContain('mia-lists allows no repository');
  await allowing(mia, 'mia-lists', 'mug/lists');
  expect((await cloud('allowed')).stdout).toContain('mug/lists on stand-in, allowed by mia-lists, no job of it came yet');
  const job = async () => show(server, await tokenOf(server, { repository: 'mug/lists', repository_id: '8' }), 'mia-lists/shop');
  expect((await job()).status).toBe(200);
  expect((await cloud('allowed')).stdout).not.toContain('no job');

  const gone = await cloud('disallow', 'Mug/lists');
  expect(gone.exitCode, gone.stderr).toBe(0);
  expect(gone.stdout).toContain('CI jobs of Mug/lists on stand-in can not send runs to mia-lists any more');
  expect((await job()).status).toBe(403);
  expect((await cloud('allowed')).stdout).toContain('allows no repository');
  const again = await cloud('disallow', 'mug/lists');
  expect(again.exitCode).not.toBe(0);
  expect(again.stderr).toContain('mia-lists does not allow mug/lists');
  expect((await cloud('disallow', 'mug/../../keys')).stderr).toContain('is no repository');
});

test('only a token of the service, for this server and still good, opens anything', async ({ server, person, request }) => {
  const mia = await enter(server, person, request, 'mia-tokens');
  await allowing(mia, 'mia-tokens', 'mug/tokens');
  const claims = { repository: 'mug/tokens', repository_id: '1' };
  const good = await tokenOf(server, claims);
  expect((await show(server, good, 'mia-tokens/shop')).status).toBe(200);
  expect((await show(server, await tokenOf(server, claims, `${server.address}/`), 'mia-tokens/shop')).status).toBe(200);
  const past = `${Math.floor(Date.now() / 1000) - 600}`;
  const [head, , signature] = good.split('.');
  const other = (await tokenOf(server, { ...claims, repository: 'mug/other' })).split('.')[1];
  const wrong = {
    'for another server': await tokenOf(server, claims, 'https://tests.acme.com'),
    'too old': await tokenOf(server, { ...claims, exp: past }),
    'signed by others': await tokenOf(server, { ...claims, signedBy: 'others' }),
    'not signed': await tokenOf(server, { ...claims, alg: 'none' }),
    'signed with the public key': await tokenOf(server, { ...claims, alg: 'HS256' }),
    'from another service': await tokenOf(server, { ...claims, iss: 'https://ci.acme.com' }),
    'changed on the way': [head, other, signature].join('.'),
    nothing: '',
  };
  for (const [name, token] of Object.entries(wrong)) {
    const { status, body } = await show(server, token, 'mia-tokens/shop');
    expect(status, `${name}: ${JSON.stringify(body)}`).toBe(401);
    expect(body.key, name).toBeUndefined();
  }
});

test('a job gets into the accounts that allow its repository, and no others', async ({ server, person, request }) => {
  const [mia, eve] = [await enter(server, person, request, 'mia-allows'), await enter(server, person, request, 'eve-allows')];
  await allowing(mia, 'mia-allows', 'mug/allowed');
  await allowing(eve, 'eve-allows', 'eve/own');
  const token = await tokenOf(server, { repository: 'eve/own', repository_id: '66' });
  const refused = await show(server, token, 'mia-allows/shop');
  expect(refused.status).toBe(403);
  // Nobody learns from it which accounts there are.
  const nowhere = await show(server, token, 'nobody-at-all/shop');
  expect(nowhere).toEqual({ status: 403, body: { error: refused.body.error.replaceAll('mia-allows', 'nobody-at-all') } });
  expect((await show(server, token, 'eve-allows/office')).status).toBe(404);

  const { body } = await show(server, token, 'eve-allows/shop');
  expect((await use(server, body.key)).body).toMatchObject({ name: 'eve/own', account: 'eve-allows', project: 'shop' });
  for (const path of ['/me', '/accounts/eve-allows/keys', '/accounts/mia-allows/runs']) expect((await use(server, body.key, path)).status).toBe(403);
  expect(await use(server, body.key, '/accounts/eve-allows/runs')).toMatchObject({ status: 200, body: { runs: [] } });
});

test('a repository that takes the name of an allowed one is refused', async ({ server, person, request }) => {
  const mia = await enter(server, person, request, 'mia-names');
  await allowing(mia, 'mia-names', 'mug/names');
  const job = async (id: string) => show(server, await tokenOf(server, { repository: 'mug/names', repository_id: id }), 'mia-names/shop');
  // Until the first job only the name is known, so that does not last.
  const listed = async () => (await mia.ask('GET', '/accounts/mia-names/repositories')).body[0];
  const { since, until } = await listed();
  expect(until - since).toBe(7 * 24 * 60 * 60 * 1000);
  expect((await job('1')).status).toBe(200);
  expect((await listed()).until).toBeUndefined();
  expect(await job('2')).toMatchObject({ status: 403, body: { error: expect.stringContaining('another one with its name') } });
  // Whoever allows it once more means the one that is there now.
  expect((await mia.ask('POST', '/accounts/mia-names/repositories', { name: 'mug/names' })).status).toBe(200);
  expect((await job('2')).status).toBe(200);
  expect((await job('1')).status).toBe(403);
});

test('jobs stop at once when their repository is not allowed any more', async ({ server, person, request }) => {
  const [mia, ben, vera] = await Promise.all(['mia-stops', 'ben-stops', 'vera-stops'].map(name => enter(server, person, request, name)));
  expect((await mia.ask('POST', '/accounts', { id: 'stoppers', name: 'Stoppers' })).status).toBe(200);
  await bring(mia, 'stoppers', ben, 'ben-stops', 'member');
  await bring(mia, 'stoppers', vera, 'vera-stops', 'viewer');
  await allowing(mia, 'stoppers', 'mug/stops');
  for (const somebody of [ben, vera]) {
    expect((await somebody.ask('POST', '/accounts/stoppers/repositories', { name: 'mug/more' })).status).toBe(403);
    expect((await somebody.ask('DELETE', '/accounts/stoppers/repositories/mug/stops')).status).toBe(403);
  }
  expect((await ben.ask('GET', '/accounts/stoppers/repositories')).body).toMatchObject([{ name: 'mug/stops', way: 'stand-in', by: 'mia-stops' }]);
  for (const name of ['shop', 'mug/', 'mug/../shop', 'mug/*']) expect((await mia.ask('POST', '/accounts/stoppers/repositories', { name })).status, name).toBe(400);

  const claims = { repository: 'mug/stops', repository_id: '5' };
  const { key } = (await show(server, await tokenOf(server, claims), 'stoppers/shop')).body;
  const begun = await use(server, key, '/runs', 'POST', JSON.stringify({ id: 'a1' }));
  expect(begun.status, begun.body.error).toBe(200);
  const teller = (await use(server, key, `/runs/${begun.body.id}/token`, 'POST')).body.key;
  expect((await use(server, teller, `/runs/${begun.body.id}/events?from=0`, 'POST')).status).toBe(200);
  expect((await mia.ask('DELETE', '/accounts/stoppers/repositories/mug/stops')).status).toBe(200);
  expect((await use(server, teller, `/runs/${begun.body.id}/events?from=0`, 'POST')).status).toBe(401);
  expect((await use(server, key, `/runs/${begun.body.id}/events?from=0`, 'POST', '{"event":"finished","passed":true,"duration":1}\n')).status).toBe(401);
  expect((await show(server, await tokenOf(server, claims), 'stoppers/shop')).status).toBe(403);

  // A team that is gone leaves nothing allowed to another one with its name.
  await mia.ask('POST', '/accounts/stoppers/repositories', { name: 'mug/stops' });
  expect((await mia.ask('DELETE', '/accounts/stoppers')).status).toBe(200);
  expect((await ben.ask('POST', '/accounts', { id: 'stoppers', name: 'Others' })).status).toBe(200);
  expect((await ben.ask('GET', '/accounts/stoppers/repositories')).body).toEqual([]);
});
