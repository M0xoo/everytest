// MySQL and MariaDB, wherever they come from. `SELFTEST_MYSQL` is the address of a server that runs already, as root.
import { existsSync, readdirSync } from 'node:fs';
import { expect, test } from '../project';
import { ONCE, STEPS, TWICE, WRONG_ROWS, checkWithout, provesMatchers, provesSteps } from './outside';
import { ALONE, HOLDS, config, containers, gone, has, killed, leaks } from './shared';

const address = process.env.SELFTEST_MYSQL;
const image = process.env.SELFTEST_MYSQL_IMAGE ?? 'mysql:9';

const SCHEMA = `CREATE TABLE things (id int AUTO_INCREMENT PRIMARY KEY, name varchar(20) UNIQUE);
CREATE TABLE parts (id int AUTO_INCREMENT PRIMARY KEY, thing int, FOREIGN KEY (thing) REFERENCES things (id));
INSERT INTO things (name) VALUES ('first');
`;

const WAITS = `import { test, expect } from 'everytest';
test('waits', async ({ database, terminal }) => {
  const url = new URL(await database.address());
  const env = { MYSQL_PWD: url.password };
  const mysql = \`mysql -h \${url.hostname} -P \${url.port} -u \${url.username} \${url.pathname.slice(1)}\`;
  expect((await terminal.exec(['sh', '-c', mysql + ' -e "CREATE TABLE later (id int)"'], { env })).exitCode).toBe(0);
  let waited = 0;
  for (let i = 0; i < 8; i++) {
    const table = i % 2 ? 'later' : 'things';
    const write = terminal.exec(['sh', '-c', \`sleep 0.1; \${mysql} -e "INSERT INTO \${table} (id) VALUES (\${i + 10})"; perl -MTime::HiRes=time -e 'print int(time * 1000)'\`], { env });
    await expect(database.table(table, { id: i + 10 })).toHaveCount(1);
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim().split('\\n').at(-1));
  }
  expect(waited).toBeLessThan(800);
});
`;

/** What a check that waits for two seconds asks the server in that time. */
const ASKS = `import { test, expect } from 'everytest';
test('asks', async ({ database }) => {
  const asked = async () => Number((await database.query("SHOW GLOBAL STATUS LIKE 'Questions'").row()).Value);
  await expect(database.table('things')).toHaveCount(1);
  const before = await asked();
  await expect(database.table('things')).not.toHaveCount(1, { timeout: 2000 }).catch(() => {});
  console.log('asked ' + (await asked() - before));
});
`;

async function ask(project, sql: string, at = address!) {
  const url = new URL(at);
  const command = ['mysql', '-h', url.hostname, '-P', url.port, '-u', url.username, '-N', '-B', '-e', sql, ...url.pathname.slice(1).split('/').filter(Boolean)];
  const { stdout, stderr, exitCode } = await project.run(command, { MYSQL_PWD: url.password });
  expect(exitCode, stderr).toBe(0);
  return stdout.trim();
}

const made = (project) => ask(project, "SELECT count(*) FROM information_schema.schemata WHERE schema_name LIKE 'everytest%'");

for (const [name, server] of [['an installed program', 'mysql'], ['a container', image], ['a server that runs', address]] as const) {
  test.describe(name, () => {
    test.beforeEach(async ({ project }) => {
      test.skip(!server, 'SELFTEST_MYSQL is not set');
      test.skip(server === image && !(await has(project, 'docker')), 'docker is not installed');
      test.skip(server === 'mysql' && !existsSync('/usr/sbin/mysqld') && !(await has(project, 'mysqld')), 'MySQL is not installed');
      project.write({ 'schema.sql': SCHEMA, 'everytest.config.ts': config(`server: '${server}'`) });
    });

    test('gives every test a database of its own', async ({ project }) => {
      project.write({ 'a.spec.ts': ALONE });
      expect((await project.check()).said).toContain('24 passed');
    });

    test('sees what an app has written', async ({ project }) => {
      project.write({ 'a.spec.ts': WAITS });
      expect((await project.check()).said).toContain('1 passed');
    });

    test('is not asked again and again where it tells of changes', async ({ project }) => {
      test.skip(server === address, 'whether it tells is up to its settings');
      project.write({ 'a.spec.ts': ASKS });
      const { said } = await project.check();
      expect(Number(said.match(/asked (\d+)/)?.[1])).toBeLessThan(40);
    });

    test('goes away with a plugin that is killed', async ({ project }) => {
      test.skip(server === address, 'it stays');
      const data = () => readdirSync('/tmp').filter((file) => file.startsWith('everytest-mysql-')).join();
      const there = () => (server === image ? containers(project) : data());
      // That of the test before may still be going away.
      await gone(project, there, 30_000);
      project.write({ 'a.spec.ts': HOLDS });
      const run = killed(project);
      await expect.poll(there, { timeout: 60_000 }).not.toBe('');
      expect((await run).said).toContain('the database plugin failed');
      await gone(project, there, 30_000);
    });
  });
}

test('an image starts its server once', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({
    Dockerfile: `FROM ${image}\nLABEL once=1\n`,
    'schema.sql': SCHEMA,
    'everytest.config.ts': config("server: 'everytest-selftest-mysql-once'"),
    'a.spec.ts': `import { test, expect } from 'everytest';
test('counts', async ({ database, terminal }) => {
  await expect(database.query('SELECT 1 AS one')).toHaveRows([{ one: 1 }]);
  const id = (await terminal.exec(['docker', 'ps', '-q', '--filter', 'ancestor=everytest-selftest-mysql-once'])).stdout.trim();
  const log = await terminal.exec(['docker', 'logs', id]);
  expect((log.stdout + log.stderr).match(/(mysqld|mariadbd): ready for connections/g)).toHaveLength(1);
});
`,
  });
  const built = await project.run(['docker', 'build', '-q', '-t', 'everytest-selftest-mysql-once', '.']);
  expect(built.exitCode).toBe(0);
  expect((await project.check()).said).toContain('1 passed');
});

test('an image keeps what it sets up itself', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({
    Dockerfile: `FROM ${image}\nCOPY own.sql /docker-entrypoint-initdb.d/\n`,
    'own.sql': 'CREATE DATABASE own; CREATE TABLE own.things (id int); INSERT INTO own.things VALUES (7);',
    'schema.sql': SCHEMA,
    'everytest.config.ts': config("server: 'everytest-selftest-mysql'"),
    'a.spec.ts': `import { test, expect } from 'everytest';
test('is there', async ({ database }) => {
  await expect(database.query('SELECT id FROM own.things')).toHaveRows([{ id: 7 }]);
});
`,
  });
  const built = await project.run(['docker', 'build', '-q', '-t', 'everytest-selftest-mysql', '.']);
  expect(built.exitCode).toBe(0);
  expect((await project.check()).said).toContain('1 passed');
});

test.describe('on a server that runs', () => {
  test.describe.configure({ mode: 'serial' });
  test.beforeEach(async ({ project }) => {
    test.skip(!address, 'SELFTEST_MYSQL is not set');
    project.write({ 'schema.sql': SCHEMA, 'everytest.config.ts': config('server: process.env.SERVER') });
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
  await terminal.run(['echo', 'started'], { env: { URL: await database.address() } });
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
    expect(await leaks(project, password)).toBe(0);
    const wrong = new URL(address!);
    wrong.password = 'wrong-but-secret';
    project.env.SERVER = wrong.href;
    const refused = (await project.check('-g', 'fails')).said;
    expect(refused).toContain(`no connection to ${wrong.hostname}:${wrong.port}: Access denied`);
    expect(refused).not.toContain('wrong-but-secret');
  });

  test('looks again and again where it may not read the log', async ({ project }) => {
    await ask(project, "CREATE USER selftest IDENTIFIED BY 'selftest'; GRANT ALL ON `everytest\\_%`.* TO selftest");
    const limited = new URL(address!);
    [limited.username, limited.password] = ['selftest', 'selftest'];
    project.env.SERVER = limited.href;
    project.write({ 'a.spec.ts': WAITS, 'b.spec.ts': ALONE });
    const { said } = await project.check();
    await expect.poll(() => made(project)).toBe('0');
    await ask(project, 'DROP USER selftest');
    expect(said).toContain('25 passed');
  });

  test('does what each step asks for, as mysql sees it', async ({ project }) => {
    const named = new URL(address!);
    named.pathname = '/selftest_steps';
    project.env.SERVER = named.href;
    project.write({ ...STEPS, 'everytest.config.ts': config('url: process.env.SERVER') });
    await provesSteps(project, 'everytest-database', ['insert', 'run', 'runFile', 'setup'], {
      count: 4,
      once: ONCE,
      twice: TWICE,
      begin: async () => {
        await ask(project, 'DROP DATABASE IF EXISTS selftest_steps; CREATE DATABASE selftest_steps');
        await ask(project, 'CREATE TABLE things (id int AUTO_INCREMENT PRIMARY KEY, name varchar(20), n int); CREATE TABLE log (said varchar(20))', named.href);
      },
      state: () => ask(project, "SELECT concat((SELECT group_concat(concat(name, ' ', ifnull(n, '-')) ORDER BY id) FROM things), ' / ', (SELECT count(*) FROM log))", named.href),
    });
    await ask(project, 'DROP DATABASE selftest_steps');
  });

  test('uses the one that is named, and empties it only when told to', async ({ project }) => {
    await ask(project, 'CREATE DATABASE selftest_named CHARACTER SET latin1');
    const named = new URL(address!);
    named.pathname = '/selftest_named';
    project.env.SERVER = named.href;
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('adds one', async ({ database }) => {
  await database.insert('things', { name: 'app' });
  await expect(database.table('things')).toHaveCount(2);
});
`,
      'everytest.config.ts': config('url: process.env.SERVER'),
    });
    expect((await project.check()).said).toContain('1 passed');
    expect((await project.check()).said).toContain("schema.sql: Table 'things' already exists");
    expect(await ask(project, 'SELECT count(*) FROM things', named.href)).toBe('2');
    project.write({ 'everytest.config.ts': config('url: process.env.SERVER, fresh: true') });
    for (let time = 0; time < 2; time++) {
      await ask(project, "INSERT INTO things (name) VALUES ('from before')", named.href);
      expect((await project.check()).said).toContain('1 passed');
      expect(await ask(project, 'SELECT group_concat(name ORDER BY id) FROM things', named.href)).toBe('first,app');
    }
    expect(await ask(project, 'SELECT @@character_set_database', named.href)).toBe('latin1');
    expect((await checkWithout(project, 'everytest-database', 'fresh')).said).toContain('already exists');
    await ask(project, 'DROP DATABASE selftest_named');
  });

  test('says so when a lock is in the way', async ({ project }) => {
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('is held up', async ({ database, terminal }) => {
  const url = new URL(await database.address());
  const login = \`-h \${url.hostname} -P \${url.port} -u \${url.username} \${url.pathname.slice(1)}\`;
  await terminal.run(\`mysql \${login} -e "LOCK TABLES things WRITE; SELECT SLEEP(20)"\`, { env: { MYSQL_PWD: url.password } });
  await expect(database.query("SELECT id FROM information_schema.processlist WHERE info = 'SELECT SLEEP(20)'")).toHaveCount(1);
  await expect(database.table('things')).toHaveCount(1, { timeout: 500 });
});
`,
    });
    const { said } = await project.check();
    expect(said).toContain('The database gave no answer. Another connection may hold a lock.');
    await expect.poll(() => made(project), { timeout: 10_000 }).toBe('0');
  });
});

test('fails what is not so', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({ 'schema.sql': SCHEMA, 'everytest.config.ts': config(`server: '${image}'`) });
  await provesMatchers(project, 'everytest-database', 'database', "await database.insert('things', { name: 'second' });", WRONG_ROWS);
});
