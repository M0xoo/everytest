// What servers before this one wrote has to be read by this one. `data/` has all that such a server had in its storage.
// When something is written in another way than before, keep what the server before wrote as well, with an everytest of before:
// KEEP_DATA=<name> EVERYTEST_UNDER_TEST=<everytest> node selftest/run.mjs server -- --project=server data.spec.ts
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { gunzipSync, gzipSync } from 'node:zlib';
import { type Server, bring, enter, everytest, expect, next, serve, test } from './team';

const DATA = join(__dirname, 'data');
const PLUGIN = JSON.stringify(join(__dirname, 'machines.mjs'));
const MACHINES = `machines: { plugin: ${PLUGIN}, start: 0.5, minute: 0.1 }\nlimits: { minutes: 200, runs: 1, longest: 10, budget: 20 }\n`;
const PNG = Buffer.concat([Buffer.from([0x89]), Buffer.from('PNG\r\n\x1a\nof before')]);
/** So much went wrong that it is too large for an entry. */
const FAILED = Array.from({ length: 10 }, (_, number) => ({ test: `pays ${number}`, error: `pays ${number}: ${'x'.repeat(8000)}` }));
const FINISHED = '{"event":"finished","passed":true,"duration":9}\n';

/** The secrets that go on being good. What is kept has only what comes of them, as the storage does. */
const SECRETS = {
  token: 'everytest_login_of-rosa-before',
  key: 'everytest_key_of-shop-before',
  job: 'everytest_job_of-shop-before',
  teller: 'everytest_run_of-going-before',
  invitation: 'for-mia-before',
  code: 'of-katherine-before',
  owner: 'of-the-owner-before',
};
const hash = (text: string) => createHash('sha256').update(text).digest('base64url');

interface Kept {
  /** When it was kept, in milliseconds since 1970. */
  at: number;
  tables: string[];
  entries: { entry: string; value: string; version: number; expires: number | null }[];
  /** Their bytes are packed. */
  files: { name: string; bytes: string; expires: number | null }[];
}

/** Runs `script` with the storage of a server that is stopped, which it has as `store`, and answers what it returns. */
function inStorage(server: Server, script: string, input: unknown = null) {
  const whole = `const { DatabaseSync } = require('node:sqlite');
    const store = new DatabaseSync(process.argv[1]);
    store.exec('PRAGMA busy_timeout = 5000');
    const input = JSON.parse(require('node:fs').readFileSync(0, 'utf8'));
    console.log(JSON.stringify((() => { ${script} })() ?? null));`;
  const given = { input: JSON.stringify(input), encoding: 'utf8' as const, maxBuffer: 1 << 28 };
  return JSON.parse(execFileSync('node', ['-e', whole, join(server.folder, 'everytest.db')], given));
}

const month = (time: number) => new Date(time).toISOString().slice(0, 7);

/** The same as if it was kept now. */
function asOfNow(text: string): Kept {
  const { at } = JSON.parse(text);
  const [now, YEAR] = [Date.now(), 365 * 24 * 60 * 60 * 1000];
  const isNear = (time: number) => Math.abs(time - at) < YEAR;
  const later = text
    // Times are in milliseconds or in seconds, and those in the names of runs count backwards.
    .replace(/(?<!\d)\d{10}(?!\d)/g, digits => (isNear(Number(digits) * 1000) ? String(Number(digits) + Math.round((now - at) / 1000)) : digits))
    .replace(/(?<!\d)\d{13}(?!\d)/g, digits => (isNear(Number(digits)) ? String(Number(digits) + now - at) : digits))
    .replace(/(?<!\d)00\d{13}(?!\d)/g, digits => (isNear(Number(digits)) ? String(Number(digits) + now - at).padStart(15, '0') : digits))
    .replace(/(?<!\d)99\d{13}(?!\d)/g, digits => (isNear(999_999_999_999_999 - Number(digits)) ? String(Number(digits) - now + at) : digits));
  return JSON.parse(later.replaceAll(month(at), month(now)));
}

async function use(server: Server, token: string, method: string, path: string, body?: string | Buffer) {
  const answer = await fetch(`${server.address}/v1${path}`, { method, headers: { authorization: `Bearer ${token}` }, body: body as any });
  const text = await answer.text();
  expect(answer.status, `${method} ${path}: ${text}`).toBe(200);
  return text.startsWith('{') || text.startsWith('[') ? JSON.parse(text.split('\n')[0]) : text;
}

test('what an everytest of now writes is kept', async ({ shape, person, request, terminal }) => {
  const name = process.env.KEEP_DATA;
  test.skip(!name || shape !== 'server', 'only when somebody wants it');
  const server = await serve(shape, MACHINES);
  try {
    const [rosa, sven] = [await enter(server, person, request, 'rosa'), await enter(server, person, request, 'sven')];
    const known = new Map([[rosa.id, 'rosa-id'], [sven.id, 'sven-id']]);
    const isSecret = (which: keyof typeof SECRETS, secret: string) => known.set(hash(secret), hash(SECRETS[which]));
    isSecret('token', rosa.token);
    const ask = async (method: string, path: string, data?: object) => {
      const { status, body } = await rosa.ask(method, path, data);
      expect(status, body.error).toBe(200);
      return body;
    };

    await ask('POST', '/accounts', { id: 'tinmug', name: 'Tinmug' });
    await bring(rosa, 'tinmug', sven, 'sven', 'member');
    const { link } = await ask('POST', '/accounts/tinmug/invitations', { who: 'mia', how: 'stand-in', role: 'member' });
    isSecret('invitation', new URL(link).pathname.split('/').at(-1)!);
    await ask('POST', '/accounts/rosa/projects', { id: 'shop' });
    await ask('PATCH', '/accounts/rosa/projects/shop', { minutes: 100 });
    const { key } = await ask('POST', '/accounts/rosa/keys', { name: 'CI', project: 'shop', minutes: 50 });
    isSecret('key', key);
    await ask('POST', '/accounts/rosa/repositories', { name: 'tinmug/shop' });
    const query = new URLSearchParams({ audience: server.address, repository: 'tinmug/shop', repository_id: '7' });
    const job = await (await fetch(`${server.service}/job?${query}`, { headers: { authorization: 'Bearer of-this-job' } })).json();
    const shown = await fetch(`${server.address}/v1/jobs`, { method: 'POST', body: JSON.stringify({ token: (job as any).value, project: 'rosa/shop' }) });
    isSecret('job', ((await shown.json()) as any).key);

    const begin = async (id: string, more: object) => {
      const run = await use(server, key, 'POST', '/runs', JSON.stringify({ id, branch: 'main', person: 'Rosa', ...more }));
      known.set(run.id, `r_${id}`);
      return run.id;
    };
    const failed = await begin('failed', {});
    const events = [
      { event: 'found', tests: [...FAILED.map(({ test }) => test), 'opens'].map(id => ({ id, project: '', file: 'a.spec.ts', line: 1, titles: [id], plugins: [] })) },
      ...FAILED.flatMap(({ test, error }) => [
        { event: 'began', test, attempt: 0, carries_on: false, at: 0, worker: 0 },
        { event: 'ended', test, status: 'failed', duration: 5, kept: false, errors: [{ message: error }], page_errors: [] },
      ]),
      { event: 'began', test: 'opens', attempt: 0, carries_on: false, at: 5, worker: 0 },
      { event: 'ended', test: 'opens', status: 'passed', duration: 5, kept: false, errors: [], page_errors: [] },
      { event: 'finished', passed: false, duration: 9 },
    ];
    await use(server, key, 'POST', `/runs/${failed}/events?from=0`, events.map(event => `${JSON.stringify(event)}\n`).join(''));
    await use(server, key, 'PUT', `/runs/${failed}/pictures/1.png`, PNG);
    const is = (run: string, state: string) => expect.poll(async () => (await ask('GET', `/runs/${run}`)).state, { timeout: 15_000 }).toBe(state);
    const passed = await begin('passed', { branch: 'other', machines: 1 });
    await is(passed, 'running');
    await use(server, key, 'POST', `/runs/${passed}/events?from=0`, FINISHED);
    await use(server, key, 'POST', `/runs/${passed}/stop`);
    const used = async () => (await ask('GET', '/accounts/rosa/usage')).used;
    await expect.poll(used).toBe(1);
    const going = await begin('going', { machines: 1 });
    await is(going, 'running');
    isSecret('teller', (await use(server, key, 'POST', `/runs/${going}/token`)).key);
    await begin('waiting', { machines: 1 });

    // Somebody is just signing in, and so is whoever runs the server.
    const page = await next(request, `${server.address}/v1/sign-in/stand-in?port=9&challenge=${hash('the command knows this')}`);
    const back = await next(request, await next(request, page, 'katherine'));
    isSecret('code', new URL(back).searchParams.get('code')!);
    const made = await terminal.exec([everytest, 'server', 'link'], { cwd: server.folder, env: { STAND_IN_SECRET: 'none', USER: 'grace' } });
    isSecret('owner', made.stdout.match(/\/v1\/owner\/(\S+)/)![1]);
    await server.stop();

    const kept = inStorage(
      server,
      `const all = (sql) => store.prepare(sql).all();
      return {
        at: Date.now(),
        tables: all("SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY type DESC, name").map(row => row.sql),
        entries: all("SELECT key AS entry, value, version, expires FROM entries ORDER BY key"),
        files: all("SELECT name, bytes, expires FROM files ORDER BY name").map(row => ({ ...row, bytes: Buffer.from(row.bytes).toString('base64') })),
      };`,
    ) as Kept;
    for (const file of kept.files) file.bytes = gzipSync(Buffer.from(file.bytes, 'base64')).toString('base64');
    for (const { entry, value } of kept.entries) {
      if (entry === 'owner') known.set(JSON.parse(value), 'this-server');
      if (entry.startsWith('person/') && JSON.parse(value).name === 'katherine') known.set(entry.slice('person/'.length), 'katherine-id');
    }
    kept.entries.sort((one, other) => one.version - other.version);
    let text = JSON.stringify(kept, null, 1);
    for (const [one, other] of known) text = text.replaceAll(one, other);
    mkdirSync(DATA, { recursive: true });
    writeFileSync(join(DATA, `${name}.json`), `${text}\n`);
  } finally {
    await server.end();
  }
});

for (const name of readdirSync(DATA)) {
  test(`a server goes on with what one of ${name.replace('.json', '')} wrote`, async ({ shape, request }) => {
    test.skip(shape === 'aws', 'it fills the file of SQLite');
    const server = await serve(shape, MACHINES);
    try {
      await server.stop();
      const { tables, entries, files } = asOfNow(readFileSync(join(DATA, name), 'utf8'));
      const unpacked = files.map(file => ({ ...file, bytes: gunzipSync(Buffer.from(file.bytes, 'base64')).toString('base64') }));
      inStorage(
        server,
        `for (const { name } of store.prepare("SELECT name FROM sqlite_schema WHERE type = 'table'").all()) store.exec('DROP TABLE ' + name);
        for (const sql of input.tables) store.exec(sql);
        const entry = store.prepare('INSERT INTO entries (key, value, version, expires) VALUES (?, ?, ?, ?)');
        for (const { entry: key, value, version, expires } of input.entries) entry.run(key, value, version, expires);
        const file = store.prepare('INSERT INTO files (name, bytes, expires) VALUES (?, ?, ?)');
        for (const { name, bytes, expires } of input.files) file.run(name, Buffer.from(bytes, 'base64'), expires);
        store.prepare('INSERT INTO versions VALUES (?)').run(Math.max(...input.entries.map(entry => entry.version)));`,
        { tables, entries, files: unpacked },
      );
      const owner = JSON.parse(entries.find(({ entry }) => entry === 'owner')!.value);
      mkdirSync(join(server.folder, 'on', owner), { recursive: true });
      writeFileSync(join(server.folder, 'on', owner, 'r_going-1'), '');
      await server.start();

      const get = (path: string) => use(server, SECRETS.token, 'GET', path);
      expect(await get('/me')).toMatchObject({ id: 'rosa-id', accounts: [{ id: 'rosa', used: 1, of: 200 }, { id: 'tinmug', used: 0 }] });
      expect(await get('/accounts/rosa/usage')).toMatchObject({ used: 1, by: [{ name: 'Rosa', projects: { shop: 1 } }] });
      expect(await get('/accounts/rosa/projects')).toEqual([{ id: 'shop', minutes: 100, keeps_files: true }]);
      expect(await get('/accounts/rosa/keys')).toMatchObject([{ name: 'CI', project: 'shop', minutes: 50, used: 1 }]);
      expect(await get('/accounts/rosa/repositories')).toMatchObject([{ name: 'tinmug/shop', way: 'stand-in' }]);
      expect(await get('/accounts/tinmug/members')).toMatchObject({ members: [{ id: 'rosa-id' }, { id: 'sven-id' }], invitations: [{ who: 'mia' }] });
      const { runs } = await get('/accounts/rosa/runs');
      expect(runs.map((run: any) => run.id)).toEqual(['r_waiting', 'r_going', 'r_passed', 'r_failed']);
      const { fixes } = await get('/accounts/rosa/fixes');
      expect(fixes.map(({ run, test, error }: any) => ({ run, test, error }))).toEqual(FAILED.map(failed => ({ run: 'r_failed', ...failed })));
      expect(await get('/runs/r_failed')).toMatchObject({ state: 'failed', tests: 11, failed: 10 });
      expect(await get('/runs/r_failed/text')).toContain('11 of 11 tests ran, 10 failed');
      expect(await get('/runs/r_failed/events?from=0')).toMatchObject({ event: 'found' });
      const picture = await request.get(`${server.address}/v1/runs/r_failed/pictures/1.png`, { headers: { authorization: `Bearer ${SECRETS.token}` } });
      expect(await picture.body()).toEqual(PNG);

      // Whoever was in the middle of something goes on.
      expect(await use(server, SECRETS.job, 'GET', '/key')).toMatchObject({ account: 'rosa', project: 'shop' });
      const claimed = await request.post(`${server.address}/v1/tokens`, { data: { code: SECRETS.code, secret: 'the command knows this' } });
      expect(claimed.status(), await claimed.text()).toBe(200);
      const linked = await request.post(`${server.address}/v1/owner`, { data: { secret: SECRETS.owner } });
      expect(linked.status(), await linked.text()).toBe(200);
      expect(await get(`/invitations/tinmug/${SECRETS.invitation}`)).toMatchObject({ role: 'member' });
      await use(server, SECRETS.teller, 'POST', '/runs/r_going/events?from=0', FINISHED);
      await use(server, SECRETS.key, 'POST', '/runs/r_going/stop');
      const state = async () => (await use(server, SECRETS.key, 'POST', '/runs/r_waiting/events?from=0')).state;
      await expect.poll(state, { timeout: 15_000 }).toBe('running');
      expect((await get('/accounts/rosa/usage')).used).toBeGreaterThan(1);
    } finally {
      await server.end();
    }
  });
}
