// Projects, and the keys for them: who may make them, what a key opens, and when it stops.
import { type Server, type Somebody, bring, enter, expect, onDisk, test } from './team';

/** What the server says to whoever has the key. */
async function use(server: Server, request: any, key: string, path = '/key', method = 'GET') {
  const answer = await request.fetch(`${server.address}/v1${path}`, { method, headers: { authorization: `Bearer ${key}` } });
  return { status: answer.status(), body: await answer.json() };
}

async function make(somebody: Somebody, account: string, more: object = {}) {
  const { status, body } = await somebody.ask('POST', `/accounts/${account}/keys`, { name: 'CI', project: 'shop', ...more });
  expect(status, body.error).toBe(200);
  return body;
}

test('a key is shown once, opens its project only, and stops when it is withdrawn', async ({ server, person, request }) => {
  const rosa = await enter(server, person, request, 'rosa');
  expect((await rosa.ask('POST', '/accounts/rosa/keys', { name: 'CI', project: 'shop' })).status).toBe(404);
  expect((await rosa.ask('POST', '/accounts/rosa/projects', { id: 'shop' })).status).toBe(200);
  const before = Date.now();
  const made = await make(rosa, 'rosa', { minutes: 50 });
  expect(made.key).toMatch(/^everytest_key_[\w-]{43}$/);
  expect(made).toMatchObject({ name: 'CI', project: 'shop', by: 'rosa', minutes: 50 });
  expect(Math.round((made.ends - before) / 86_400_000)).toBe(90);

  const [listed] = (await rosa.ask('GET', '/accounts/rosa/keys')).body;
  const { key, ...about } = made;
  expect(listed).toEqual(about);
  expect(JSON.stringify(listed)).not.toContain(key);

  expect(await use(server, request, key)).toMatchObject({ status: 200, body: { name: 'CI', account: 'rosa', project: 'shop' } });
  const [used] = (await rosa.ask('GET', '/accounts/rosa/keys')).body;
  expect(Math.abs(used.last - Date.now())).toBeLessThan(30_000);

  for (const [method, path] of [['GET', '/me'], ['GET', '/accounts/rosa/keys'], ['GET', '/accounts/rosa/projects'], ['DELETE', '/accounts/rosa/projects/shop']]) {
    expect((await use(server, request, key, path, method)).status, `${method} ${path}`).toBe(403);
  }
  // The id is no key, as others see it.
  for (const wrong of [`${key}a`, key.slice(0, -1), 'everytest_key_', `everytest_key_${made.id}`]) {
    expect((await use(server, request, wrong)).status, wrong).toBe(401);
  }
  expect((await rosa.ask('DELETE', `/accounts/rosa/keys/${made.id}`)).status).toBe(200);
  expect(await use(server, request, key)).toMatchObject({ status: 401, body: { error: expect.stringContaining('withdrawn') } });
  expect((await rosa.ask('GET', '/accounts/rosa/keys')).body).toEqual([]);
});

test('a key that only reads sees the runs of its project and changes nothing', async ({ server, person, request }) => {
  const nora = await enter(server, person, request, 'nora');
  for (const id of ['shop', 'blog']) await nora.ask('POST', '/accounts/nora/projects', { id });
  const writes = await make(nora, 'nora');
  const { key, ...about } = await make(nora, 'nora', { name: 'board', reads: true });
  expect([writes.reads, about.reads]).toEqual([false, true]);
  expect((await nora.ask('GET', '/accounts/nora/keys')).body.find(({ id }) => id === about.id)).toMatchObject({ reads: true });
  const begin = async (by: string, id: string) => {
    const answer = await request.post(`${server.address}/v1/runs`, { headers: { authorization: `Bearer ${by}` }, data: { id } });
    return { status: answer.status(), body: await answer.json() };
  };
  const { id: run } = (await begin(writes.key, 'one')).body;
  const { id: other } = (await begin((await make(nora, 'nora', { project: 'blog' })).key, 'two')).body;

  expect(await use(server, request, key)).toMatchObject({ status: 200, body: { reads: true } });
  expect((await use(server, request, key, '/accounts/nora/runs')).body.runs).toMatchObject([{ id: run }]);
  expect(await use(server, request, key, `/runs/${run}`)).toMatchObject({ status: 200, body: { id: run } });
  expect((await use(server, request, key, `/runs/${other}`)).status).toBe(404);
  expect((await use(server, request, key, '/accounts/nora/runs?project=blog')).status).toBe(403);

  expect(await begin(key, 'three')).toMatchObject({ status: 403, body: { error: 'this key can only read' } });
  for (const [method, path] of [['POST', 'events'], ['POST', 'token'], ['POST', 'stop'], ['POST', 'shells'], ['PUT', 'pictures/1.png']])
    expect((await use(server, request, key, `/runs/${run}/${path}`, method)).status, path).toBe(403);
  expect((await use(server, request, writes.key, `/runs/${run}`)).body.state).toBe('running');
  expect((await nora.ask('POST', '/accounts/nora/keys', { name: 'odd', project: 'shop', reads: true, minutes: 5 })).status).toBe(400);
});

test('the files of the server have no key', async ({ server, person, request }) => {
  const hugo = await enter(server, person, request, 'hugo');
  await hugo.ask('POST', '/accounts/hugo/projects', { id: 'shop' });
  const { key, id } = await make(hugo, 'hugo');
  await use(server, request, key);
  const content = onDisk(server);
  expect(content.includes(id)).toBe(true);
  expect(content.includes(key)).toBe(false);
  expect(content.includes(key.replace('everytest_key_', ''))).toBe(false);
});

test('a key ends by itself', async ({ server, person, request }) => {
  const tim = await enter(server, person, request, 'tim');
  await tim.ask('POST', '/accounts/tim/projects', { id: 'shop' });
  expect((await tim.ask('POST', '/accounts/tim/keys', { name: 'old', project: 'shop', ends: Date.now() - 1000 })).status).toBe(400);
  const { key } = await make(tim, 'tim', { ends: Date.now() + 3000 });
  expect((await use(server, request, key)).status).toBe(200);
  await expect.poll(async () => (await use(server, request, key)).status, { timeout: 10_000 }).toBe(401);
  expect((await tim.ask('GET', '/accounts/tim/keys')).body).toEqual([]);
});

test('members make projects and keys, viewers only look, strangers see nothing', async ({ server, person, request }) => {
  const owner = await enter(server, person, request, 'paula');
  const member = await enter(server, person, request, 'quinn');
  const viewer = await enter(server, person, request, 'rolf');
  const stranger = await enter(server, person, request, 'sara');
  await owner.ask('POST', '/accounts', { id: 'mill' });
  await bring(owner, 'mill', member, 'quinn', 'member');
  await bring(owner, 'mill', viewer, 'rolf', 'viewer');
  const status = async (somebody: Somebody, method: string, path: string, data?: object) => (await somebody.ask(method, `/accounts/mill${path}`, data)).status;

  for (const id of ['', 'Shop', 'a/b', '-a']) expect(await status(member, 'POST', '/projects', { id }), id).toBe(400);
  expect(await status(viewer, 'POST', '/projects', { id: 'shop' })).toBe(403);
  expect(await status(member, 'POST', '/projects', { id: 'shop' })).toBe(200);
  expect(await status(owner, 'POST', '/projects', { id: 'shop' })).toBe(409);
  const { id: byOwner } = await make(owner, 'mill');
  const { id: byMember } = await make(member, 'mill');

  expect((await viewer.ask('GET', '/accounts/mill/projects')).body).toEqual([{ id: 'shop', keeps_files: true }]);
  expect(await status(viewer, 'GET', '/keys')).toBe(403);
  expect(await status(viewer, 'POST', '/keys', { name: 'mine', project: 'shop' })).toBe(403);
  expect(await status(viewer, 'DELETE', `/keys/${byMember}`)).toBe(403);
  expect(await status(member, 'DELETE', `/keys/${byOwner}`)).toBe(403);
  expect(await status(member, 'DELETE', `/keys/${byMember}`)).toBe(200);
  expect(await status(member, 'PATCH', '/projects/shop', { minutes: 10 })).toBe(403);
  expect(await status(member, 'DELETE', '/projects/shop')).toBe(403);
  expect(await status(owner, 'PATCH', '/projects/shop', { minutes: 10 })).toBe(200);
  expect(await status(member, 'PATCH', '/projects/shop', { keeps_files: false })).toBe(403);
  // What is left out stays as it is.
  const change = async (asked: object) => (await owner.ask('PATCH', '/accounts/mill/projects/shop', asked)).body;
  expect(await change({ keeps_files: false })).toEqual({ id: 'shop', minutes: 10, keeps_files: false });
  expect(await change({ minutes: null })).toEqual({ id: 'shop', keeps_files: false });
  expect(await change({ minutes: 10, keeps_files: true })).toEqual({ id: 'shop', minutes: 10, keeps_files: true });
  expect((await viewer.ask('GET', '/accounts/mill/projects')).body).toEqual([{ id: 'shop', minutes: 10, keeps_files: true }]);

  const asked: [string, string, object?][] = [
    ['GET', '/projects'],
    ['POST', '/projects', { id: 'other' }],
    ['PATCH', '/projects/shop', { minutes: 1 }],
    ['DELETE', '/projects/shop'],
    ['GET', '/keys'],
    ['POST', '/keys', { name: 'mine', project: 'shop' }],
    ['DELETE', `/keys/${byOwner}`],
  ];
  for (const [method, path, data] of asked) expect(await status(stranger, method, path, data), `${method} ${path}`).toBe(404);
  // Nor through an account that they are in.
  expect((await stranger.ask('DELETE', `/accounts/sara/keys/${byOwner}`)).status).toBe(404);
});

test('keys stop with whoever made them, with the project and with the team', async ({ server, person, request }) => {
  const owner = await enter(server, person, request, 'uma');
  const vera = await enter(server, person, request, 'vera');
  await owner.ask('POST', '/accounts', { id: 'weave' });
  for (const id of ['shop', 'blog']) await owner.ask('POST', '/accounts/weave/projects', { id });
  const good = async (made: { key: string }) => (await use(server, request, made.key)).status === 200;

  await bring(owner, 'weave', vera, 'vera', 'member');
  const mine = await make(owner, 'weave');
  const [first, second] = [await make(vera, 'weave', { name: 'first' }), await make(vera, 'weave', { name: 'second', project: 'blog' })];
  expect(await good(first)).toBe(true);
  const { members } = (await owner.ask('GET', '/accounts/weave/members')).body;
  expect(members.find(({ id }) => id === vera.id).keys.map(({ name }) => name).sort()).toEqual(['first', 'second']);
  expect((await vera.ask('GET', '/accounts/weave/members')).body.members.some(({ keys }) => keys)).toBe(false);
  await owner.ask('DELETE', `/accounts/weave/members/${vera.id}`);
  expect([await good(mine), await good(first), await good(second)]).toEqual([true, false, false]);

  await bring(owner, 'weave', vera, 'vera', 'member');
  const lowered = await make(vera, 'weave');
  await owner.ask('PATCH', `/accounts/weave/members/${vera.id}`, { role: 'viewer' });
  expect(await good(lowered)).toBe(false);

  const blog = await make(owner, 'weave', { project: 'blog' });
  await owner.ask('DELETE', '/accounts/weave/projects/shop');
  expect([await good(mine), await good(blog)]).toEqual([false, true]);
  await owner.ask('DELETE', '/accounts/weave');
  expect(await good(blog)).toBe(false);
});

test('a key made while its maker is taken out does not outlive them', async ({ server, person, request }) => {
  const owner = await enter(server, person, request, 'wanda');
  const xeno = await enter(server, person, request, 'xeno');
  await owner.ask('POST', '/accounts', { id: 'race' });
  await owner.ask('POST', '/accounts/race/projects', { id: 'shop' });
  for (let round = 0; round < 10; round += 1) {
    await bring(owner, 'race', xeno, 'xeno', 'member');
    const making = Array.from({ length: 4 }, () => xeno.ask('POST', '/accounts/race/keys', { name: 'late', project: 'shop' }));
    const [out, ...made] = await Promise.all([owner.ask('DELETE', `/accounts/race/members/${xeno.id}`), ...making]);
    expect(out.status).toBe(200);
    for (const { status, body } of made) {
      expect([200, 404]).toContain(status);
      if (status === 200) expect((await use(server, request, body.key)).status).toBe(401);
    }
  }
  expect((await owner.ask('GET', '/accounts/race/keys')).body).toEqual([]);
});
