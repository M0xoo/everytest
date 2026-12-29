// Postgres, wherever it comes from. `SELFTEST_POSTGRES` is the address of a server that runs already, as its owner.
import { existsSync, readdirSync } from 'node:fs';
import { expect, test } from '../project';
import { ONCE, STEPS, TWICE, checkWithout, provesSteps } from './outside';

const address = process.env.SELFTEST_POSTGRES;
const image = process.env.SELFTEST_POSTGRES_IMAGE ?? 'postgres:18-alpine';

const SCHEMA = `CREATE TABLE things (id serial PRIMARY KEY, name text UNIQUE);
CREATE TABLE parts (id serial PRIMARY KEY, thing integer REFERENCES things);
INSERT INTO things (name) VALUES ('first');
`;

const config = (options: string) => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 60_000, use: { databaseOptions: { setup: ['schema.sql'], ${options} } } });
`;

const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ database }) => {
  await expect(database.table('things')).toHaveRows([{ id: 1, name: 'first' }]);
  await database.insert('things', { name: 'mine' });
  await expect(database.table('things')).toHaveRows([{ id: 1, name: 'first' }, { id: 2, name: 'mine' }]);
});
`;

// A check that hears of a write goes on at once. One that only looks now and then needs half a second for each.
const WAITS = `import { test, expect } from 'everytest';
test('waits', async ({ database, terminal }) => {
  const env = { URL: await database.address() };
  await terminal.exec(['psql', env.URL, '-c', 'CREATE TABLE later (id int)']);
  let waited = 0;
  for (let i = 0; i < 8; i++) {
    const table = i % 2 ? 'later' : 'things';
    const write = terminal.exec(['sh', '-c', \`sleep 0.1; psql "$URL" -c "INSERT INTO \${table} (id) VALUES (\${i + 10})"; perl -MTime::HiRes=time -e 'print int(time * 1000)'\`], { env });
    await expect(database.table(table, { id: i + 10 })).toHaveCount(1);
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim().split('\\n').at(-1));
  }
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(LIMIT);
});
`;

const HOLDS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('holds', async ({ database }) => {
  await expect(database.table('things')).toHaveCount(1);
  writeFileSync('open', '');
  await expect(database.table('things')).toHaveCount(2, { timeout: 50_000 });
});
`;

async function has(project, program: string) {
  return (await project.run(['sh', '-c', `command -v ${program}`])).exitCode === 0;
}

async function ask(project, sql: string, at = address!) {
  const { stdout, stderr, exitCode } = await project.run(['psql', at, '-XAtc', sql]);
  expect(exitCode, stderr).toBe(0);
  return stdout.trim();
}

const made = (project) => ask(project, "SELECT count(*) FROM pg_database WHERE datname LIKE 'everytest%'");

/** Kills the plugin of a run in which a test is open. */
async function killed(project) {
  const run = project.check();
  await expect.poll(() => project.has('open'), { timeout: 60_000 }).toBe(true);
  await project.run(['sh', '-c', `for p in /proc/[0-9]*; do
    tr '\\0' '\\n' <$p/environ 2>/dev/null | grep -qx "XDG_CACHE_HOME=${project.at('cache')}" && grep -qx everytest-datab $p/comm && kill -9 \${p#/proc/}
  done; true`]);
  return run;
}

for (const [name, server] of [['an installed program', 'postgres'], ['a container', image], ['a server that runs', address]] as const) {
  test.describe(name, () => {
    test.beforeEach(async ({ project }) => {
      test.skip(!server, 'SELFTEST_POSTGRES is not set');
      test.skip(server === image && !(await has(project, 'docker')), 'docker is not installed');
      test.skip(server === 'postgres' && !existsSync('/usr/lib/postgresql') && !(await has(project, 'initdb')), 'Postgres is not installed');
      project.write({ 'schema.sql': SCHEMA, 'everytest.config.ts': config(`server: '${server}'`) });
      project.env.TMPDIR = project.at('');
    });

    test('gives every test a database of its own', async ({ project }) => {
      project.write({ 'a.spec.ts': ALONE });
      const { said, exitCode } = await project.check();
      expect(said).toContain('24 passed');
      expect(exitCode).toBe(0);
    });

    test('tells a check when an app has written', async ({ project }) => {
      project.write({ 'a.spec.ts': WAITS.replace('LIMIT', '800') });
      const { said } = await project.check();
      expect(said).toContain('1 passed');
    });

    test('is kept by a session until that is stopped', async ({ project }) => {
      test.skip(server === address, 'it stays');
      project.write({
        'a.spec.ts': `import { test } from 'everytest';
test('says where', async ({ database }) => console.log('at ' + new URL(await database.address()).port));
`,
      });
      const port = async () => (await project.checkAgain()).said.match(/at (\d+)/)![1];
      const first = await port();
      expect(await port()).toBe(first);
      const answers = async () => (await project.run(['pg_isready', '-h', '127.0.0.1', '-p', first])).exitCode;
      expect(await answers()).toBe(0);
      await project.stop();
      await expect.poll(answers, { timeout: 20_000 }).toBe(2);
    });

    test('goes away with a plugin that is killed', async ({ project }) => {
      test.skip(server === address, 'it stays');
      const containers = async () => (await project.run(['docker', 'ps', '-aq', '--filter', 'label=everytest'])).stdout.trim();
      const data = () => readdirSync(project.directory).filter((file) => file.startsWith('everytest-postgres-'));
      // That of the test before may still be going away.
      if (server === image) await expect.poll(containers, { timeout: 20_000 }).toBe('');
      project.write({ 'a.spec.ts': HOLDS });
      const run = killed(project);
      await expect.poll(async () => (server === image ? (await containers()) !== '' : data().length > 0), { timeout: 60_000 }).toBe(true);
      expect((await run).said).toContain('the database plugin failed');
      if (server === image) await expect.poll(containers, { timeout: 20_000 }).toBe('');
      else await expect.poll(data, { timeout: 20_000 }).toEqual([]);
    });
  });
}

test.describe('on a server that runs', () => {
  test.describe.configure({ mode: 'serial' });
  test.beforeEach(async ({ project }) => {
    test.skip(!address, 'SELFTEST_POSTGRES is not set');
    project.write({ 'schema.sql': SCHEMA, 'everytest.config.ts': config(`server: process.env.SERVER`) });
    project.env.SERVER = address!;
  });

  test('leaves nothing, and nothing of a run that was killed', async ({ project }) => {
    await ask(project, 'CREATE DATABASE everytest_of_somebody');
    project.write({ 'a.spec.ts': HOLDS });
    await killed(project);
    expect(Number(await made(project))).toBeGreaterThan(1);
    project.write({ 'a.spec.ts': ALONE });
    expect((await project.check()).said).toContain('24 passed');
    await expect.poll(() => made(project)).toBe('1');
    await ask(project, 'DROP DATABASE everytest_of_somebody');
  });

  test('never shows a password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('fails', async ({ database, terminal }) => {
  const env = { URL: await database.address() };
  await terminal.run('psql "$URL" -c "SELECT 1"', { env });
  await expect(terminal).toHaveExitCode(0);
  await expect(database.table('things')).toHaveCount(9, { timeout: 100 });
});
test('cannot start', async ({ database, terminal }) => {
  await terminal.run(['no-such-program', await database.address()]);
});
`,
    });
    project.edit('everytest.config.ts', 'use: {', "use: { trace: 'on',");
    const { said } = await project.check('--reporter', 'list,json');
    expect(said).toContain('2 failed');
    expect(said).toContain(':***@');
    expect(said).not.toContain(password);
    const { stdout } = await project.run(['sh', '-c', `find .everytest test-results -name '*.zip' -exec unzip -oqd unpacked {} \\; 2>/dev/null
      ls unpacked | wc -l; grep -rl --exclude-dir=cache -F "$PASSWORD" . | wc -l`], { PASSWORD: password });
    const [files, leaks] = stdout.trim().split('\n').map(Number);
    expect(files).toBeGreaterThan(0);
    expect(leaks).toBe(0);
  });

  test('says where it is not, without the password', async ({ project }) => {
    const wrong = new URL(address!);
    wrong.port = '1';
    project.write({ 'a.spec.ts': ALONE });
    project.env.SERVER = wrong.href;
    const { said: refused } = await project.check('-g', 'test 10');
    expect(refused).toContain(`no connection to ${wrong.hostname}:1`);
    expect(refused).not.toContain(wrong.password);
  });

  test('looks again and again where it may not add triggers', async ({ project }) => {
    await ask(project, "CREATE ROLE selftest LOGIN CREATEDB PASSWORD 'selftest'");
    const limited = new URL(address!);
    [limited.username, limited.password] = ['selftest', 'selftest'];
    project.env.SERVER = limited.href;
    project.write({ 'a.spec.ts': WAITS.replace('LIMIT', '800'), 'b.spec.ts': ALONE });
    const { said } = await project.check();
    await expect.poll(() => ask(project, "SELECT count(*) FROM pg_database WHERE pg_get_userbyid(datdba) = 'selftest'")).toBe('0');
    await ask(project, 'DROP ROLE selftest');
    expect(said).toContain('25 passed');
  });

  test('does what each step asks for, as psql sees it', async ({ project }) => {
    const named = new URL(address!);
    named.pathname = '/selftest_steps';
    project.env.SERVER = named.href;
    project.write({ ...STEPS, 'everytest.config.ts': config('url: process.env.SERVER') });
    await provesSteps(project, 'everytest-database', ['insert', 'run', 'runFile', 'setup'], {
      count: 4,
      once: ONCE,
      twice: TWICE,
      begin: async () => {
        await ask(project, 'DROP DATABASE IF EXISTS selftest_steps WITH (FORCE)');
        await ask(project, 'CREATE DATABASE selftest_steps');
        await ask(project, 'CREATE TABLE things (id serial PRIMARY KEY, name text, n int); CREATE TABLE log (said text)', named.href);
      },
      state: () => ask(project, "SELECT string_agg(name || ' ' || coalesce(n::text, '-'), ',' ORDER BY id) || ' / ' || (SELECT count(*) FROM log) FROM things", named.href),
    });
    await ask(project, 'DROP DATABASE selftest_steps');
  });

  test('uses the one that is named, and empties it only when told to', async ({ project }) => {
    await ask(project, 'CREATE DATABASE selftest_named');
    const named = new URL(address!);
    named.pathname = '/selftest_named';
    project.env.SERVER = named.href;
    const spec = `import { test, expect } from 'everytest';
test('adds one', async ({ database }) => {
  await database.insert('things', { name: 'app' });
  await expect(database.table('things')).toHaveCount(2);
});
`;
    project.write({ 'a.spec.ts': spec, 'everytest.config.ts': config('url: process.env.SERVER') });
    expect((await project.check()).said).toContain('1 passed');
    expect(await ask(project, 'SELECT count(*) FROM things', named.href)).toBe('2');
    expect(await ask(project, "SELECT count(*) FROM pg_namespace WHERE nspname = 'everytest'", named.href)).toBe('0');
    const again = await project.check();
    expect(again.said).toContain('schema.sql: relation "things" already exists');
    expect(await ask(project, 'SELECT count(*) FROM things', named.href)).toBe('2');
    project.write({ 'everytest.config.ts': config('url: process.env.SERVER, fresh: true') });
    for (let time = 0; time < 2; time++) {
      await ask(project, "INSERT INTO things (name) VALUES ('from before')", named.href);
      expect((await project.check()).said).toContain('1 passed');
      expect(await ask(project, "SELECT string_agg(name, ',' ORDER BY id) FROM things", named.href)).toBe('first,app');
    }
    expect((await checkWithout(project, 'everytest-database', 'fresh')).said).toContain('already exists');
    await ask(project, 'DROP DATABASE selftest_named');
  });

  test('says so when a lock is in the way', async ({ project }) => {
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('is held up', async ({ database, terminal }) => {
  const env = { URL: await database.address() };
  await terminal.run('psql "$URL" -c "BEGIN; LOCK things; SELECT pg_sleep(20)"', { env });
  await expect(database.query('SELECT FROM pg_locks WHERE mode = $1 AND granted', 'AccessExclusiveLock')).toHaveCount(1);
  await expect(database.table('things')).toHaveCount(1, { timeout: 500 });
});
`,
    });
    const { said } = await project.check();
    expect(said).toContain('The database gave no answer. Another connection may hold a lock.');
  });

  test('says in which line of the setup it went wrong', async ({ project }) => {
    project.write({ 'a.spec.ts': ALONE, 'schema.sql': `${SCHEMA}\nCREATE TABEL oops (id int);\n` });
    const { said } = await project.check('-g', 'test 10');
    expect(said).toContain('schema.sql:5: syntax error at or near "TABEL"');
    await expect.poll(() => made(project)).toBe('0');
  });
});
