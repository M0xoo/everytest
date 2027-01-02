// MongoDB: a server that runs, one in a container and one that is installed.
import { readdirSync } from 'node:fs';
import { expect, test } from '../project';
import { checkWithout, provesMatchers, provesSteps } from './outside';
import { containers, gone, has, killed, leaks } from './shared';

const address = process.env.SELFTEST_MONGODB;
const image = process.env.SELFTEST_MONGODB_IMAGE ?? 'mongo:8';
/** The shell of MongoDB, which can be in a container. */
const shell = (process.env.SELFTEST_MONGOSH ?? 'mongosh').split(' ');

const config = (options: string) => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 60_000, use: { mongodbOptions: { ${options} } } });
`;

const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ mongodb }) => {
  await expect(mongodb.find('things')).toBeEmpty();
  await mongodb.insert('things', { _id: 1, of: i });
  await expect(mongodb.find('things')).toHaveDocuments([{ _id: 1, of: i }]);
});
`;

const HOLDS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('holds', async ({ mongodb }) => {
  await mongodb.insert('things', { held: true });
  writeFileSync('open', '');
  await expect(mongodb.find('things')).toHaveCount(2, { timeout: 50_000 });
});
`;

/** Every document has the time at which it was written, and the clock is the same. */
const WAITS = `import { test, expect } from 'everytest';
test('waits', async ({ mongodb, terminal }) => {
  const script = 'for (let n = 0; n < 8; n++) { sleep(200); db.jobs.insertOne({ n, at: Date.now() }); }';
  const writes = terminal.exec([...${JSON.stringify(shell)}, await mongodb.address(), '--quiet', '--eval', script]);
  let waited = 0;
  for (let n = 0; n < 8; n++) {
    await expect(mongodb.find('jobs', { n })).toHaveCount(1, { timeout: 20_000 });
    const seen = Date.now();
    waited += seen - (await mongodb.find('jobs', { n }).document()).at;
  }
  expect((await writes).exitCode).toBe(0);
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(800);
});
`;

async function ask(project, script: string, at = address!) {
  const { stdout, stderr, exitCode } = await project.run([...shell, at, '--quiet', '--eval', script]);
  expect(exitCode, stderr).toBe(0);
  return stdout.trim();
}

const made = (project) => ask(project, "db.adminCommand({ listDatabases: 1, nameOnly: true }).databases.filter(({ name }) => name.startsWith('everytest')).map(({ name }) => name).join()");

for (const [name, server] of [['an installed program', 'mongodb'], ['a container', image], ['a server that runs', address]] as const) {
  test.describe(name, () => {
    test.beforeEach(async ({ project }) => {
      test.skip(!server, 'SELFTEST_MONGODB is not set');
      test.skip(server === image && !(await has(project, 'docker')), 'docker is not installed');
      test.skip(server === 'mongodb' && !(await has(project, 'mongod')), 'MongoDB is not installed');
      project.write({ 'everytest.config.ts': config(`server: '${server}'`) });
      project.env.TMPDIR = project.at('');
    });

    test('gives every test a database of its own', async ({ project }) => {
      project.write({ 'a.spec.ts': ALONE });
      const { said, exitCode } = await project.check();
      expect(said).toContain('24 passed');
      expect(exitCode).toBe(0);
    });

    test('sees at once what an app writes', async ({ project }) => {
      project.write({ 'a.spec.ts': WAITS });
      expect((await project.check()).said).toContain('1 passed');
    });

    test('goes away with a plugin that is killed', async ({ project }) => {
      test.skip(server === address, 'it stays');
      const data = () => readdirSync(project.directory).filter((file) => file.startsWith('everytest-mongodb-')).join();
      const there = () => (server === image ? containers(project) : data());
      // That of the test before may still be going away.
      await gone(project, there, 20_000);
      project.write({ 'a.spec.ts': HOLDS });
      const run = killed(project, 'everytest-mongodb');
      await expect.poll(there, { timeout: 60_000 }).not.toBe('');
      expect((await run).said).toContain('the mongodb plugin failed');
      await gone(project, there, 20_000);
    });
  });
}

test.describe('on a server that runs', () => {
  test.describe.configure({ mode: 'serial' });
  test.beforeEach(async ({ project }) => {
    test.skip(!address, 'SELFTEST_MONGODB is not set');
    project.write({ 'everytest.config.ts': config('server: process.env.SERVER') });
    project.env.SERVER = address!;
  });

  test('leaves nothing, and nothing of a run that was killed', async ({ project }) => {
    await ask(project, "db.getSiblingDB('everytest_of_somebody').things.insertOne({})");
    project.write({ 'a.spec.ts': HOLDS });
    expect((await killed(project, 'everytest-mongodb')).said).toContain('the mongodb plugin failed');
    expect(await made(project)).toMatch(/everytest_[0-9a-f]{16}_0/);
    project.write({ 'a.spec.ts': ALONE });
    expect((await project.check()).said).toContain('24 passed');
    await expect.poll(() => made(project), { timeout: 20_000 }).toBe('everytest_of_somebody');
    await ask(project, "db.getSiblingDB('everytest_of_somebody').dropDatabase()");
  });

  test('never shows a password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('fails', async ({ mongodb, terminal }) => {
  await mongodb.insert('things', { of: 'mine' });
  await terminal.run('echo "$URL" | wc -c', { env: { URL: await mongodb.address() } });
  await expect(terminal).toHaveExitCode(0);
  await expect(mongodb.find('things')).toContainDocument({ of: 'yours' }, { timeout: 100 });
});
test('cannot start', async ({ mongodb, terminal }) => {
  await terminal.run(['no-such-program', await mongodb.address()]);
});
`,
    });
    project.edit('everytest.config.ts', 'use: {', "use: { trace: 'on',");
    const { said } = await project.check('--reporter', 'list,json');
    expect(said).toContain('2 failed');
    expect(said).toContain(':***@');
    expect(said).toContain('collection "things": 1 documents');
    expect(said).not.toContain(password);
    expect(await leaks(project, password)).toBe(0);
  });

  test('says where it is not, without the password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({ 'a.spec.ts': ALONE });
    project.env.SERVER = `mongodb://root:${password}@localhost:1/`;
    const nowhere = (await project.check('-g', 'test 10')).said;
    expect(nowhere).toContain('no connection to localhost:1');
    expect(nowhere).not.toContain(password);
    project.env.SERVER = address!.replace(password, 'wrong-word');
    const refused = (await project.check('-g', 'test 10')).said;
    expect(refused).toMatch(/authentication failed/i);
    expect(refused).not.toContain('wrong-word');
  });

  test('does what each step asks for, as mongosh sees it', async ({ project }) => {
    const mine = `${address}steps?authSource=admin`;
    project.env.SERVER = mine;
    project.write({
      'everytest.config.ts': config('url: process.env.SERVER'),
      'a.spec.ts': `import { test } from 'everytest';
test.describe.configure({ mode: 'serial' });
test('adds a document', async ({ mongodb }) => { await mongodb.insert('things', { name: 'one', n: 1 }); });
test('adds documents', async ({ mongodb }) => { await mongodb.insert('things', [{ name: 'two', at: { $date: '2030-01-02T03:04:05Z' } }, { name: 'three', in: { deep: [1] } }]); });
test('runs a command', async ({ mongodb }) => { await mongodb.run({ update: 'things', updates: [{ q: { name: 'one' }, u: { $inc: { n: 10 } }, multi: true }] }); });
`,
    });
    const first = (n: number) => `{"name":"one","n":${n}}`;
    const others = '{"name":"two","at":"2030-01-02T03:04:05.000Z"},{"name":"three","in":{"deep":[1]}}';
    await provesSteps(project, 'everytest-mongodb', ['insert', 'run'], {
      count: 3,
      once: `[${first(11)},${others}]`,
      twice: `[${first(21)},${others},${first(11)},${others}]`,
      begin: () => ask(project, 'db.dropDatabase()', mine),
      state: () => ask(project, 'JSON.stringify(db.things.find({}, { _id: 0 }).sort({ $natural: 1 }).toArray())', mine),
    });
    await ask(project, 'db.dropDatabase()', mine);
  });

  test('uses the one that is named, and empties it only when told to', async ({ project }) => {
    const mine = `${address}mine?authSource=admin`;
    await ask(project, 'db.dropDatabase(); db.things.createIndex({ name: 1 }, { unique: true }); db.things.insertOne({ name: "kept" })', mine);
    project.env.SERVER = mine;
    project.write({
      'everytest.config.ts': config('url: process.env.SERVER'),
      'a.spec.ts': `import { test, expect } from 'everytest';
test('sees it', async ({ mongodb }) => {
  await expect(mongodb.find('things')).toHaveDocuments([{ name: 'kept' }], { timeout: 1000 });
  await mongodb.insert('things', { name: 'added' });
});
`,
    });
    expect((await project.check()).said).toContain('1 passed');
    expect(await ask(project, 'db.things.countDocuments()', mine)).toBe('2');
    project.write({ 'everytest.config.ts': config('fresh: true, url: process.env.SERVER') });
    expect((await project.check()).said).toContain('no documents');
    expect(await ask(project, 'db.things.countDocuments() + " " + db.things.getIndexes().length', mine)).toBe('0 2');
    await ask(project, 'db.things.insertOne({ name: "kept" })', mine);
    expect((await checkWithout(project, 'everytest-mongodb', 'fresh')).said).toContain('1 passed');
    expect(await ask(project, 'db.things.countDocuments()', mine)).toBe('2');
  });
});

test('fails what is not so', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({ 'everytest.config.ts': config(`server: '${image}'`) });
  await provesMatchers(project, 'everytest-mongodb', 'mongodb', "await mongodb.insert('things', { name: 'one', n: 1 }); await mongodb.insert('things', { name: 'two', n: 2 });", [
    "expect(mongodb.find('things')).toHaveCount(1, SOON)",
    "expect(mongodb.find('things', { n: 1 })).not.toHaveCount(1, SOON)",
    "expect(mongodb.find('things')).toBeEmpty(SOON)",
    "expect(mongodb.find('none')).not.toBeEmpty(SOON)",
    "expect(mongodb.find('things')).toHaveDocuments([{ name: 'one' }], SOON)",
    "expect(mongodb.find('things')).toHaveDocuments([{ name: 'two' }, { name: 'one' }], SOON)",
    "expect(mongodb.find('things')).not.toHaveDocuments([{ name: 'one' }, { name: 'two' }], SOON)",
    "expect(mongodb.find('things')).toContainDocument({ name: 'one', n: 2 }, SOON)",
    "expect(mongodb.find('things')).toContainDocument({ name: 'one', colour: 'red' }, SOON)",
    "expect(mongodb.find('things')).not.toContainDocument({ n: 1 }, SOON)",
    "expect(mongodb.find('things')).toContainDocument({ name: undefined }, SOON)",
    "expect(mongodb.find('things', { name: undefined })).toHaveCount(2, SOON)",
  ]);
});
