// `everytest check --on everytest`: the tests of a project run on a machine that the server gives, and what comes of it is here and there.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { ask as s3, dynamo } from './aws';
import { type Server, type Somebody, ended, enter, expect, lambda, serve, started, test as base } from './team';

const everytest = process.env.EVERYTEST_UNDER_TEST!;
const PLUGIN = JSON.stringify(join(__dirname, 'machines.mjs'));

interface Shop {
  home: string;
  env: Record<string, string | null>;
  write(files: Record<string, string>): void;
  read(name: string): string;
  has(name: string): boolean;
  check(key: string | undefined, ...given: string[]): Promise<{ exitCode: number; stdout: string; stderr: string }>;
}

const test = base.extend<{ cloud: Server & { stop(): Promise<void>; start(): Promise<void> }; shop: Shop }>({
  cloud: async ({ shape }, use) => {
    const others: Awaited<ReturnType<typeof started>>[] = [];
    const server = await serve(shape, async (folder, table) => {
      // Nothing goes through a server that is only there for one request.
      if (shape !== 'server') others.push(await started(['node', join(__dirname, 'door.mjs'), folder], folder, {}));
      if (shape === 'aws') others.push(await lambda(folder));
      const aws = () => `plugin: aws, image: "arn:aws:lambda:us-east-1:none:microvm-image:tests", table: ${table}, processor: arm64, memory: 4, start: 0, minute: 0, endpoint: "${others[1].address}"`;
      return `machines: { ${shape === 'aws' ? aws() : `plugin: ${PLUGIN}`} }\nlimits: { minutes: 20, longest: 5 }\n`;
    });
    await use(server as any);
    for (const other of others) await ended(other.process);
    await server.end();
  },
  shop: async ({ terminal, cloud }, use) => {
    const folder = realpathSync(mkdtempSync('/tmp/et-'));
    const [project, home] = ['shop', 'home'].map(name => join(folder, name));
    for (const path of [project, home]) mkdirSync(path);
    const agents = { CLAUDECODE: null, CURSOR_AGENT: null, GEMINI_CLI: null };
    const env: Shop['env'] = { ...agents, HOME: home, XDG_CACHE_HOME: join(home, '.cache'), XDG_CONFIG_HOME: join(home, '.config'), NO_COLOR: '1', CI: '1', EVERYTEST_SERVER: cloud.address };
    await use({
      home,
      env,
      write: files => {
        for (const [name, text] of Object.entries(files)) {
          mkdirSync(dirname(join(project, name)), { recursive: true });
          writeFileSync(join(project, name), text);
        }
      },
      read: name => readFileSync(join(project, name), 'utf8'),
      has: name => existsSync(join(project, name)),
      check: (key, ...given) => terminal.exec(['sh', '-c', 'echo $$ > "$HOME/pid"; exec "$0" "$@"', everytest, 'check', '--on', 'everytest', ...given], { cwd: project, env: { ...env, EVERYTEST_KEY: key ?? null } as any }),
    });
    rmSync(folder, { recursive: true, force: true });
  },
});

async function keyFor(somebody: Somebody, project: string): Promise<string> {
  expect((await somebody.ask('POST', `/accounts/${somebody.account}/projects`, { id: project })).status).toBe(200);
  const made = await somebody.ask('POST', `/accounts/${somebody.account}/keys`, { name: 'CI', project });
  expect(made.status, made.body.error).toBe(200);
  return made.body.key;
}

const log = (server: Server) => {
  const file = join(server.folder, 'machines.log');
  return existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n') : [];
};
const theRun = async (somebody: Somebody) => (await somebody.ask('GET', `/accounts/${somebody.account}/runs`)).body.runs[0];
/** The files of whoever began the run that have this text in them. */
const filesWith = (shop: Shop, text: string) =>
  readdirSync(shop.home, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile() && readFileSync(join(entry.parentPath, entry.name)).includes(text))
    .map(entry => entry.name);

/** Goes on until somebody makes the file `go`, and writes `begun` when it begins. */
const WAITS = `import { test } from 'everytest';
import { existsSync, writeFileSync } from 'node:fs';
test('waits', async () => {
  test.setTimeout(100_000);
  writeFileSync('begun', '');
  while (!existsSync('go')) await new Promise(ready => setTimeout(ready, 100));
});
`;

/** The folder of the project on the machine of a run, once a test has begun there. */
async function there(terminal: any, server: Server, id: string): Promise<string> {
  const file = join(server.folder, `${id}-1.home`);
  await expect.poll(() => existsSync(file), { timeout: 20_000 }).toBe(true);
  const home = readFileSync(file, 'utf8');
  let found = '';
  await expect
    .poll(async () => (found = (await terminal.exec(['find', home, '-name', 'begun', '-type', 'f'])).stdout.trim()), { timeout: 40_000 })
    .not.toBe('');
  return found.replace(/\/begun$/, '');
}

test('tests run on a machine of the server, and what they leave comes back', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  shop.write({
    'a.spec.ts': `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('knows where it is', async () => { writeFileSync('where.txt', [process.env.EVERYTEST_ON, process.env.HOME, process.env.EVERYTEST_KEY].join(' ')); });
`,
  });
  const { exitCode, stdout, stderr } = await shop.check(key);
  expect(exitCode, stdout + stderr).toBe(0);
  expect(stdout).toContain('1 passed');
  const run = await theRun(rosa);
  expect(run).toMatchObject({ state: 'passed', tests: 1, done: 1, failed: 0, by: { kind: 'ci' } });
  expect(stderr).toContain(`This run: ${cloud.address}/runs/${run.id}`);
  // It has a home of its own, and no key.
  expect(shop.read('where.txt')).toBe(`everytest ${readFileSync(join(cloud.folder, `${run.id}-1.home`), 'utf8')} `);
  await expect.poll(() => log(cloud)).toEqual([`start ${run.id}-1 5`, `stop ${run.id}-1`]);
  expect(filesWith(shop, key)).toEqual([]);
});

const TEXTS = Array.from({ length: 250 }, (_, at) => `text ${at}`);
/** Reads 250 files, and goes on until the machine has sent them to the server. */
const READS = `import { test } from 'everytest';
import { readFileSync, writeFileSync } from 'node:fs';
test('reads them', async () => {
  const texts = Array.from({ length: 250 }, (_, at) => readFileSync('in/' + at + '.txt', 'utf8'));
  writeFileSync('texts.json', JSON.stringify(texts));
  await new Promise(done => setTimeout(done, 3000));
});
`;
function writeTexts(shop: Shop) {
  shop.write({ 'a.spec.ts': READS, ...Object.fromEntries(TEXTS.map((text, at) => [`in/${at}.txt`, text])) });
}
/** Does this in the file of SQLite. */
function change(server: Server, sql: string) {
  const script = `const store = new (require('node:sqlite').DatabaseSync)(process.argv[1]);
    store.exec('PRAGMA busy_timeout = 5000');
    console.log(JSON.stringify(store.prepare(process.argv[2]).all()))`;
  return JSON.parse(execFileSync('node', ['-e', script, join(server.folder, 'everytest.db'), sql], { encoding: 'utf8' }));
}
/** Whether all files came from the command, and what the tests read. */
async function reads(shop: Shop, key: string) {
  const { exitCode, stdout, stderr } = await shop.check(key);
  expect(exitCode, stdout + stderr).toBe(0);
  const sent = Number(/Sending (\d+) files/.exec(stdout + stderr)?.[1] ?? 0);
  return { all: sent > 250, none: sent === 0, texts: JSON.parse(shop.read('texts.json')) };
}

test('a new machine has the files of the last run, and only what changed is sent', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  writeTexts(shop);
  expect(await reads(shop, key)).toEqual({ all: true, none: false, texts: TEXTS });
  shop.write({ 'in/7.txt': 'changed' });
  const changed = TEXTS.map((text, at) => (at === 7 ? 'changed' : text));
  expect(await reads(shop, key)).toEqual({ all: false, none: true, texts: changed });
  // Another project has nothing of them, and they go with their own.
  expect((await reads(shop, await keyFor(rosa, 'office'))).all).toBe(true);
  expect((await rosa.ask('DELETE', `/accounts/${rosa.account}/projects/shop`)).status).toBe(200);
  expect((await reads(shop, await keyFor(rosa, 'shop'))).all).toBe(true);
});

test('a project that keeps no files has none on the server, and its tests run', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  const keeps = async (keeps_files: boolean) => {
    const { status, body } = await rosa.ask('PATCH', `/accounts/${rosa.account}/projects/shop`, { keeps_files });
    expect({ status, keeps_files: body.keeps_files }).toEqual({ status: 200, keeps_files });
  };
  writeTexts(shop);
  await reads(shop, key);
  const [, bucket] = /bucket: ([^,]+)/.exec(readFileSync(join(cloud.folder, 'server.yml'), 'utf8')) ?? [];
  const versions = async () => ((await s3('s3', 'GET', `/${bucket}?prefix=pack%2F&versions=`)).match(/<Key>/g) ?? []).length;
  if (bucket) expect(await versions()).toBeGreaterThan(0);
  await keeps(false);
  // Not even an old version is left.
  if (bucket) expect(await versions()).toBe(0);
  expect(await reads(shop, key)).toEqual({ all: true, none: false, texts: TEXTS });
  // Neither what was there before nor what came since.
  await keeps(true);
  expect((await reads(shop, key)).all).toBe(true);
  expect((await reads(shop, key)).none).toBe(true);
});

test('the server itself removes files whose day has come', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  writeTexts(shop);
  await reads(shop, key);
  // As if it was the first day of 1970 plus one, and for all files of the project.
  const files = `pack/${rosa.account}/shop/`;
  const yml = readFileSync(join(cloud.folder, 'server.yml'), 'utf8');
  const [, table] = /table: ([^,]+)/.exec(yml) ?? [];
  const [, bucket] = /bucket: ([^,]+)/.exec(yml) ?? [];
  const name = '00000001-' + 'a'.repeat(43);
  if (table) await dynamo('PutItem', { TableName: table, Item: { group: { S: 'old-packs' }, name: { S: name }, value: { S: JSON.stringify(files) }, version: { N: '1' } } });
  else change(cloud, `INSERT INTO entries (key, value, version) VALUES ('old-packs/${name}', '"${files}"', 1)`);
  const left = async () =>
    bucket
      ? ((await s3('s3', 'GET', `/${bucket}?prefix=pack%2F&versions=`)).match(/<Key>/g) ?? []).length
      : change(cloud, "SELECT name FROM files WHERE name LIKE 'pack/%'").length;
  expect(await left()).toBeGreaterThan(0);
  await cloud.stop();
  await cloud.start();
  const afterClock = async () => {
    await request.post(`${cloud.address}/v1/clock`);
    return await left();
  };
  await expect.poll(afterClock, { timeout: 30_000 }).toBe(0);
  // The next run has to send them again, and is fine.
  expect(await reads(shop, key)).toEqual({ all: true, none: false, texts: TEXTS });
});

test('files that no run used for 7 days are gone, and each day of use begins them anew', async ({ cloud, shop, shape, person, request }) => {
  test.skip(shape === 'aws', 'it changes the file of SQLite');
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  const DAY = 24 * 60 * 60;
  const sql = (text: string) => change(cloud, text);
  const kept = () => sql("SELECT name, expires FROM files WHERE name LIKE 'pack/%' ORDER BY name");
  writeTexts(shop);
  await reads(shop, key);
  const first = kept();
  expect(first.length).toBeGreaterThan(0);
  for (const { expires } of first) expect(expires).toBeLessThanOrEqual(Date.now() / 1000 + 6 * DAY);
  sql(`UPDATE entries SET value = json_set(value, '$.made', json_extract(value, '$.made') - ${2 * DAY}) WHERE key LIKE 'pack/%'`);
  expect((await reads(shop, key)).none).toBe(true);
  const second = kept();
  expect(second.length).toBe(first.length);
  expect(second.map(({ name }) => name)).not.toEqual(first.map(({ name }) => name));
  // Seven days go by, and nobody writes anything.
  await cloud.stop();
  for (const table of ['entries', 'files']) sql(`UPDATE ${table} SET expires = expires - ${7 * DAY} WHERE ${table === 'files' ? 'name' : 'key'} LIKE 'pack/%'`);
  await cloud.start();
  await rosa.ask('GET', '/me');
  await expect.poll(kept).toEqual([]);
  expect((await reads(shop, key)).all).toBe(true);
});

test('as many tests run there at once as it has processors, unless the config says another number', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  const processors = navigator.hardwareConcurrency;
  test.skip(processors < 2, 'there is only one processor');
  // Each waits until all of them are there.
  const waits = (run: string, name: string, timeout: number) => `import { readdirSync, writeFileSync } from 'node:fs';
import { test, expect } from 'everytest';
test('${name}', async () => {
  writeFileSync('${run}-${name}.txt', '');
  await expect.poll(() => readdirSync('.').filter(name => name.startsWith('${run}-')).length, { timeout: ${timeout} }).toBe(${processors});
});
`;
  const files = (run: string, timeout: number) => Object.fromEntries(Array.from({ length: processors }, (_, at) => [`t${at}.spec.ts`, waits(run, `t${at}`, timeout)]));
  shop.write(files('all', 10_000));
  const all = await shop.check(key);
  expect(all.exitCode, all.stdout + all.stderr).toBe(0);
  expect(all.stdout).toContain(`${processors} passed`);
  shop.write({ ...files('one', 500), 'everytest.config.ts': 'export default { workers: 1, maxFailures: 1 };\n' });
  const one = await shop.check(key);
  expect(one.exitCode, one.stdout + one.stderr).toBe(1);
  expect(one.stdout).toContain('1 failed');
});

test('a test that fails there fails here, and is among what is to fix', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  shop.write({ 'a.spec.ts': "import { test, expect } from 'everytest';\ntest('adds', async () => { expect(1 + 1).toBe(3); });\n" });
  const { exitCode, stdout, stderr } = await shop.check(key);
  expect(exitCode, stdout + stderr).toBe(1);
  expect(stdout).toContain('1 failed');
  expect(await theRun(rosa)).toMatchObject({ state: 'failed', tests: 1, failed: 1 });
  expect((await rosa.ask('GET', `/accounts/${rosa.account}/fixes`)).body.fixes).toMatchObject([{ titles: ['adds'], tests: 1 }]);
});

test('a secret of everytest.yml goes there, and is shown nowhere', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  shop.env.SHOP_WORD = `word-${Date.now()}`;
  shop.write({
    'everytest.yml': 'sandbox:\n  secrets: [SHOP_WORD]\n',
    'a.spec.ts': "import { test, expect } from 'everytest';\ntest('has it', async () => { expect(process.env.SHOP_WORD).toBe('none'); });\n",
  });
  const { exitCode, stdout, stderr } = await shop.check(key);
  expect(exitCode, stdout + stderr).toBe(1);
  expect(stdout).toContain('•••');
  const fixes = await rosa.ask('GET', `/accounts/${rosa.account}/fixes`);
  expect(fixes.body.fixes).toMatchObject([{ titles: ['has it'] }]);
  expect(stdout + stderr + JSON.stringify(fixes.body)).not.toContain(shop.env.SHOP_WORD);
});

test('a sandbox that would need a machine inside of that machine is refused', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'everytest.yml': 'sandbox:\n  machine: vm\n', 'a.spec.ts': "import { test } from 'everytest';\ntest('runs', () => {});\n" });
  const { exitCode, stdout, stderr } = await shop.check(await keyFor(rosa, 'shop'));
  expect(stderr).toContain('which cannot start on everytest: each run has a machine of its own there');
  expect(stdout).not.toContain('passed');
  expect(exitCode).toBe(1);
  expect(log(cloud)).toEqual([]);
});

test('without a machine nothing runs, and the reason is no failed test', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n" });
  const nobody = await shop.check(undefined);
  expect(nobody.exitCode).toBe(1);
  expect(nobody.stderr).toContain('EVERYTEST_KEY');
  // Where nothing answers, a machine that never came cannot be stopped either.
  for (const name of ['broken', 'no-stop']) writeFileSync(join(cloud.folder, name), '');
  const broken = await shop.check(await keyFor(rosa, 'shop'));
  expect(broken.exitCode).toBe(1);
  expect(broken.stderr).toMatch(/no machine could be started, which is not your fault: .*there are (no machines today|too many machines)/);
  expect(broken.stdout).not.toContain('failed');
  expect(await theRun(rosa)).toMatchObject({ state: 'refused' });
});

test('a run waits for its machine for as long as that takes', async ({ shape, cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n" });
  const taken = join(cloud.folder, 'taken');
  writeFileSync(taken, '');
  const checked = shop.check(await keyFor(rosa, 'shop'));
  await expect.poll(async () => (await theRun(rosa))?.state).toBe('running');
  // Longer than a machine may take to answer once it is on.
  await new Promise(over => setTimeout(over, 32_000));
  rmSync(taken);
  const { exitCode, stdout, stderr } = await checked;
  expect(exitCode, stdout + stderr).toBe(0);
  expect(stderr).toContain(`Waiting for its machine: ${shape === 'aws' ? 'it is not on yet' : 'other runs have them'}`);
});

test('a machine that is on a moment later is used at once', async ({ shape, cloud, shop, person, request }) => {
  test.skip(shape === 'aws', 'the stand-in of AWS has no clock');
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n" });
  writeFileSync(join(cloud.folder, 'starts-slowly'), '');
  const { exitCode, stdout, stderr } = await shop.check(await keyFor(rosa, 'shop'));
  expect(exitCode, stdout + stderr).toBe(0);
  const [, name] = log(cloud)[0].split(' ');
  // Its home is made when something first runs on it, 0.2 s after its start at the soonest.
  const since = (await theRun(rosa)).started;
  expect(statSync(join(cloud.folder, `${name}.home`)).mtimeMs - since).toBeLessThan(1000);
});

test('a group of machines.yml with that name comes first', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n", 'machines.yml': 'everytest:\n  machines:\n    linux: { nowhere: box }\n' });
  const { exitCode, stderr } = await shop.check(await keyFor(rosa, 'shop'));
  expect(exitCode).toBe(1);
  expect(stderr).toContain('nowhere');
  expect(log(cloud)).toEqual([]);
});

test('another plugin can be the way to the machine of a server, and only it gets the key', async ({ cloud, shop, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const key = await keyFor(rosa, 'shop');
  // It leaves the work to ours, and writes down what it was asked for.
  const way = `import { spawn } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
const ours = spawn(${JSON.stringify(join(dirname(everytest), 'everytest-cloud'))}, { stdio: ['pipe', 'pipe', 'inherit'] });
const hellos = new Set();
createInterface({ input: process.stdin }).on('line', line => {
  const message = JSON.parse(line);
  if (message.method === 'hello') hellos.add(message.id);
  if (message.method === 'open') {
    const { colour, key, ...options } = message.params.options;
    appendFileSync('asked.txt', JSON.stringify({ colour, hasKey: key.length > 9, ...options }) + '\\n');
    message.params.options = { key, ...options };
  }
  ours.stdin.write(JSON.stringify(message) + '\\n');
}).on('close', () => ours.stdin.end());
createInterface({ input: ours.stdout }).on('line', line => {
  const message = JSON.parse(line);
  if (hellos.delete(message.id)) message.result.options.push({ name: 'colour', description: 'Its own' });
  process.stdout.write(JSON.stringify(message) + '\\n');
});
ours.on('exit', () => process.exit());
`;
  const sha256 = createHash('sha256').update(way).digest('hex');
  shop.write({
    'a.spec.ts': "import { test } from 'everytest';\ntest('a', () => {});\n",
    'way.mjs': way,
    'machines.yml': 'everytest:\n  machines: server\n  connection: { plugin: ./way.mjs, colour: red }\n',
    'everytest.lock': JSON.stringify({ programs: { './way.mjs': { sha256 } } }),
  });
  const { exitCode, stdout, stderr } = await shop.check(key);
  expect(exitCode, stdout + stderr).toBe(0);
  expect(stdout).toContain('1 passed');
  const { id } = await theRun(rosa);
  expect(JSON.parse(shop.read('asked.txt').split('\n')[0])).toEqual({ colour: 'red', hasKey: true, server: cloud.address, run: id });
  expect(stdout + stderr).not.toContain(key);
  expect(filesWith(shop, key)).toEqual([]);
  shop.write({ 'way.mjs': `${way}\n` });
  expect((await shop.check(key)).stderr).toContain('is not what everytest.lock has a checksum of');
});

test('a run that is stopped loses its machine at once, and the command says why it ends', async ({ cloud, shop, person, request, terminal }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': WAITS });
  const checking = shop.check(await keyFor(rosa, 'shop'));
  await expect.poll(async () => (await theRun(rosa))?.state, { timeout: 20_000 }).toBe('running');
  const { id } = await theRun(rosa);
  await there(terminal, cloud, id);
  expect((await rosa.ask('POST', `/runs/${id}/stop`)).status).toBe(200);
  const { exitCode, stderr } = await checking;
  expect(exitCode).toBe(1);
  expect(stderr).toContain(`It can be followed at ${cloud.address}/runs/${id}`);
  expect(stderr).toContain('somebody stopped it');
  expect(await theRun(rosa)).toMatchObject({ state: 'stopped', why: 'somebody stopped it' });
  expect(log(cloud)).toEqual([`start ${id}-1 5`, `stop ${id}-1`]);
});

test('a run goes on when the server is started again', async ({ shape, cloud, shop, person, request, terminal }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': WAITS });
  const checking = shop.check(await keyFor(rosa, 'shop'));
  await expect.poll(async () => (await theRun(rosa))?.state, { timeout: 20_000 }).toBe('running');
  const { id } = await theRun(rosa);
  const folder = await there(terminal, cloud, id);
  await cloud.stop();
  await cloud.start();
  writeFileSync(join(folder, 'go'), '');
  const { exitCode, stdout, stderr } = await checking;
  expect(exitCode, stdout + stderr).toBe(0);
  // Whoever is with the machine alone does not notice.
  if (shape === 'server') expect(stderr).toContain('Connected again');
  expect(stdout.match(/1 passed/g)).toHaveLength(1);
  expect(await theRun(rosa)).toMatchObject({ state: 'passed', tests: 1 });
});

test('a connection that breaks before the first word from there is told of when it is back', async ({ shape, cloud, shop, person, request, terminal }) => {
  test.skip(shape !== 'server', 'whoever is with the machine alone does not notice');
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': WAITS });
  writeFileSync(join(cloud.folder, 'mute'), '');
  const checking = shop.check(await keyFor(rosa, 'shop'));
  await expect.poll(async () => (await theRun(rosa))?.state, { timeout: 20_000 }).toBe('running');
  const { id } = await theRun(rosa);
  const folder = await there(terminal, cloud, id);
  await cloud.stop();
  rmSync(join(cloud.folder, 'mute'));
  await cloud.start();
  writeFileSync(join(folder, 'go'), '');
  const { exitCode, stdout, stderr } = await checking;
  expect(exitCode, stdout + stderr).toBe(0);
  expect(stderr).toMatch(/is lost.*connecting again…[^]*Connected again/);
  expect(stdout.match(/1 passed/g)).toHaveLength(1);
});

for (const isLetGo of [false, true]) {
  const title = isLetGo ? 'and whose machine is gone says where to read how it went' : 'still says how it went';
  test(`a run that ends while the connection is lost ${title}`, async ({ cloud, shop, person, request, terminal }) => {
    const rosa = await enter(cloud, person, request, 'rosa');
    shop.write({ 'a.spec.ts': WAITS });
    const checking = shop.check(await keyFor(rosa, 'shop'));
    await expect.poll(async () => (await theRun(rosa))?.state, { timeout: 20_000 }).toBe('running');
    const { id } = await theRun(rosa);
    const folder = await there(terminal, cloud, id);
    const signal = (name: string) => terminal.exec(['kill', name, readFileSync(join(shop.home, 'pid'), 'utf8').trim()]);
    expect((await signal('-STOP')).exitCode).toBe(0);
    await cloud.stop();
    await cloud.start();
    writeFileSync(join(folder, 'go'), '');
    await expect.poll(async () => (await theRun(rosa)).state, { timeout: 20_000 }).toBe('passed');
    if (isLetGo) expect((await rosa.ask('POST', `/runs/${id}/stop`)).status).toBe(200);
    expect((await signal('-CONT')).exitCode).toBe(0);
    const { exitCode, stdout, stderr } = await checking;
    expect(exitCode, stdout + stderr).toBe(0);
    if (isLetGo) expect(stderr).toContain(`The tests ended without this computer: ${cloud.address}/runs/${id}`);
    else expect(stdout.match(/1 passed/g), stderr).toHaveLength(1);
  });
}

test('only the key of its project gets onto the machine of a run', async ({ cloud, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const [key, other] = [await keyFor(rosa, 'shop'), await keyFor(rosa, 'office')];
  const ask = async (token: string, path: string, data?: object) => {
    const answer = await request.fetch(`${cloud.address}/v1${path}`, { method: 'POST', headers: { authorization: `Bearer ${token}` }, data: data ?? '' });
    return { status: answer.status(), body: await answer.json() };
  };
  const { id } = (await ask(key, '/runs', { id: 'a', machines: 1 })).body;
  await expect.poll(async () => (await ask(key, `/runs/${id}/events?from=0`)).body.state).toBe('running');
  const command = { command: 'echo no > "$HOME/hello"' };
  for (const way of ['reach', 'shells']) {
    expect((await ask(other, `/runs/${id}/${way}`, command)).status).toBe(404);
    expect((await ask(rosa.token, `/runs/${id}/${way}`, command)).status).toBe(404);
    expect((await ask('everytest_key_made up', `/runs/${id}/${way}`, command)).status).toBe(401);
  }
  expect((await ask(key, `/runs/${id}/shells/guessed`)).status).toBe(404);
  expect((await ask(other, `/runs/${id}/stop`)).status).toBe(404);
  // One that has no machine, and one that is over.
  const plain = (await ask(key, '/runs', { id: 'b' })).body.id;
  expect(await ask(key, `/runs/${plain}/shells`, command)).toMatchObject({ status: 409, body: { error: 'this run has no machine' } });
  expect((await ask(key, `/runs/${id}/stop`)).status).toBe(200);
  for (const way of ['reach', 'shells'])
    expect(await ask(key, `/runs/${id}/${way}`, command)).toMatchObject({ status: 409, body: { error: 'somebody stopped it' } });
  expect(existsSync(join(cloud.folder, `${id}-1.home`)) && existsSync(join(readFileSync(join(cloud.folder, `${id}-1.home`), 'utf8'), 'hello'))).toBe(false);
});

test('a run goes on when the computer that began it is gone', async ({ cloud, shop, person, request, terminal }) => {
  // Its machine is only given back once nothing is heard for a minute.
  test.setTimeout(150_000);
  const rosa = await enter(cloud, person, request, 'rosa');
  shop.write({ 'a.spec.ts': WAITS });
  const checking = shop.check(await keyFor(rosa, 'shop'));
  await expect.poll(async () => (await theRun(rosa))?.state, { timeout: 20_000 }).toBe('running');
  const { id } = await theRun(rosa);
  const folder = await there(terminal, cloud, id);
  await expect.poll(async () => (await theRun(rosa)).tests).toBe(1);
  await terminal.exec(['kill', '-9', readFileSync(join(shop.home, 'pid'), 'utf8').trim()]);
  await checking;
  writeFileSync(join(folder, 'go'), '');
  await expect.poll(async () => await theRun(rosa), { timeout: 20_000 }).toMatchObject({ state: 'passed', tests: 1, done: 1 });
  // Nobody fetches anything from the machine, so it is given back.
  await expect.poll(() => log(cloud), { timeout: 90_000 }).toEqual([`start ${id}-1 5`, `stop ${id}-1`]);
});

test('what a machine tells the server with can do nothing else', async ({ cloud, person, request }) => {
  const rosa = await enter(cloud, person, request, 'rosa');
  const [key, other] = [await keyFor(rosa, 'shop'), await keyFor(rosa, 'office')];
  const ask = async (token: string, method: string, path: string, data = '') => {
    const answer = await request.fetch(`${cloud.address}/v1${path}`, { method, headers: { authorization: `Bearer ${token}` }, data });
    return { status: answer.status(), body: await answer.json() };
  };
  const begin = async (id: string) => (await ask(key, 'POST', '/runs', JSON.stringify({ id, machines: 1 }))).body.id;
  const [id, second] = [await begin('a'), await begin('b')];
  await expect.poll(async () => (await ask(key, 'POST', `/runs/${id}/events?from=0`)).body.state).toBe('running');
  expect((await ask(other, 'POST', `/runs/${id}/token`)).status).toBe(404);
  const token = (await ask(key, 'POST', `/runs/${id}/token`)).body.key;
  expect((await ask(token, 'POST', `/runs/${id}/events?from=0`)).status).toBe(200);
  for (const [method, path] of [
    ['POST', `/runs/${second}/events?from=0`],
    ['POST', '/runs'],
    ['GET', `/runs/${second}/pack`],
    ['PUT', `/runs/${second}/pack`],
    ['POST', `/runs/${id}/token`],
    ['POST', `/runs/${id}/stop`],
    ['POST', `/runs/${id}/shells`],
    ['POST', `/runs/${id}/reach`],
    ['GET', '/key'],
    ['GET', '/me'],
  ])
    expect((await ask(token, method, path)).status, `${method} ${path}`).toBe(403);
  // Only a machine asks for the files that wait for it, and nobody else hears whether there are any.
  const reader = (await rosa.ask('POST', `/accounts/${rosa.account}/keys`, { name: 'reader', project: 'shop', reads: true })).body.key;
  const piece = `/runs/${id}/pack/${'a'.repeat(43)}/0`;
  for (const path of [`/runs/${id}/pack`, piece])
    for (const method of ['GET', 'PUT'])
      for (const given of [key, other, reader]) expect((await ask(given, method, path)).status, `${method} ${path}`).toBe(403);
  expect((await ask(token, 'GET', piece)).status).toBe(404);
});
