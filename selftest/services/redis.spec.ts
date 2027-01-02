// Redis and Valkey: a server that runs, one in a container and one that is installed.
import { chmodSync, readdirSync } from 'node:fs';
import { expect, test } from '../project';
import { checkWithout, provesMatchers, provesSteps } from './outside';
import { containers, gone, has, killed, leaks } from './shared';

const address = process.env.SELFTEST_REDIS;
const image = process.env.SELFTEST_REDIS_IMAGE ?? 'redis:8-alpine';

const config = (options: string) => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 60_000, use: { redisOptions: { ${options} } } });
`;

const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ redis }) => {
  await expect(redis.keys('*')).toHaveCount(0);
  await redis.set('cart', { of: i });
  await redis.run('INCR', 'visits');
  await expect(redis.keys('*')).toHaveValue(['cart', 'visits']);
  await expect(redis.key('cart')).toHaveValue({ of: i });
  await expect(redis.key('visits')).toHaveValue(1);
});
`;

const HOLDS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('holds', async ({ redis }) => {
  await redis.set('held', 1);
  writeFileSync('open', '');
  await expect(redis.key('later')).toExist({ timeout: 50_000 });
});
`;

/** The server says when it wrote, and the clock is the same. */
const WAITS = `import { test, expect } from 'everytest';
test('waits', async ({ redis, terminal }) => {
  const env = { URL: await redis.address() };
  const script = "redis.call('RPUSH', KEYS[1], ARGV[1]) local now = redis.call('TIME') return now[1] * 1000 + math.floor(now[2] / 1000)";
  let waited = 0;
  for (let i = 0; i < 8; i++) {
    const write = terminal.exec(['sh', '-c', 'sleep 0.1; redis-cli --no-auth-warning -u "$URL" EVAL "$SCRIPT" 1 jobs ' + i], { env: { ...env, SCRIPT: script } });
    await expect(redis.key('jobs')).toContain(i);
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim());
  }
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(800);
});
`;

/** Every connection begins on database 0, also that of an app that goes on to another. */
const CONNECTS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test.describe.configure({ mode: 'parallel' });
test('ends', async ({ redis }) => {
  writeFileSync('address', await redis.address());
  await expect.poll(async () => String(await redis.run('CLIENT', 'LIST'))).toContain('cmd=blpop');
});
test('connects', async ({ terminal }) => {
  const script = 'until [ -s address ]; do sleep 0.05; done; URL=$(cat address); redis-cli --no-auth-warning -u "\${URL%/*}" BLPOP nothing 3 2>&1';
  const { stdout, exitCode } = await terminal.exec(['sh', '-c', script]);
  expect(stdout.trim()).toBe('');
  expect(exitCode).toBe(0);
});
`;

async function ask(project, ...command: string[]) {
  const { stdout, stderr, exitCode } = await project.run(['redis-cli', '--no-auth-warning', '-u', address!, ...command]);
  expect(exitCode, stderr).toBe(0);
  return stdout.trim();
}

/** The databases that have keys. */
const used = async (project) => [...(await ask(project, 'INFO', 'keyspace')).matchAll(/^db(\d+)/gm)].map(([, number]) => Number(number));

for (const [name, server] of [['an installed program', 'redis'], ['a container', image], ['a server that runs', address]] as const) {
  test.describe(name, () => {
    test.beforeEach(async ({ project }) => {
      test.skip(!server, 'SELFTEST_REDIS is not set');
      test.skip(server === image && !(await has(project, 'docker')), 'docker is not installed');
      test.skip(server === 'redis' && !(await has(project, 'redis-server')), 'Redis is not installed');
      project.write({ 'everytest.config.ts': config(`server: '${server}'`) });
      project.env.TMPDIR = project.at('');
    });

    test('gives every test an empty database', async ({ project }) => {
      project.write({ 'a.spec.ts': ALONE });
      const { said, exitCode } = await project.check();
      expect(said).toContain('24 passed');
      expect(exitCode).toBe(0);
    });

    test('leaves alone who only just connects', async ({ project }) => {
      project.write({ 'a.spec.ts': CONNECTS });
      expect((await project.check()).said).toContain('2 passed');
    });

    test('sees at once what an app writes', async ({ project }) => {
      project.write({ 'a.spec.ts': WAITS });
      expect((await project.check()).said).toContain('1 passed');
    });

    test('goes away with a plugin that is killed', async ({ project }) => {
      test.skip(server === address, 'it stays');
      const data = () => readdirSync(project.directory).filter((file) => file.startsWith('everytest-redis-')).join();
      const there = () => (server === image ? containers(project) : data());
      // That of the test before may still be going away.
      await gone(project, there, 20_000);
      project.write({ 'a.spec.ts': HOLDS });
      const run = killed(project, 'everytest-redis');
      await expect.poll(there, { timeout: 60_000 }).not.toBe('');
      expect((await run).said).toContain('the redis plugin failed');
      await gone(project, there, 20_000);
    });
  });
}

test('a container goes away when its server hears no signal', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({
    Dockerfile: `FROM ${image}\nCOPY --chmod=755 start /usr/local/bin/docker-entrypoint.sh\n`,
    start: '#!/bin/sh\ntrap "" INT TERM\n"$@" &\nwait\n',
    'everytest.config.ts': config("server: 'everytest-selftest-deaf'"),
    'a.spec.ts': ALONE,
  });
  const built = await project.run(['docker', 'build', '-q', '-t', 'everytest-selftest-deaf', '.']);
  expect(built.exitCode).toBe(0);
  const there = () => containers(project);
  await gone(project, there, 20_000);
  expect((await project.check()).said).toContain('24 passed');
  await gone(project, there, 20_000);
});

test('a container goes away when Docker loses the end of its input', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  const docker = (await project.run(['sh', '-c', 'command -v docker'])).stdout.trim();
  project.write({
    'bin/docker': `#!/bin/sh\n[ "$1" = run ] || exec ${docker} "$@"\nsleep 50 | ${docker} "$@"\n`,
    'everytest.config.ts': config(`server: '${image}'`),
    'a.spec.ts': HOLDS,
  });
  chmodSync(project.at('bin/docker'), 0o755);
  const there = () => containers(project);
  await gone(project, there, 20_000);
  project.env.PATH = `${project.at('bin')}:${process.env.PATH}`;
  const run = killed(project, 'everytest-redis');
  await expect.poll(there, { timeout: 60_000 }).not.toBe('');
  expect((await run).said).toContain('the redis plugin failed');
  await gone(project, there, 20_000);
});

test.describe('on a server that runs', () => {
  test.describe.configure({ mode: 'serial' });
  test.beforeEach(async ({ project }) => {
    test.skip(!address, 'SELFTEST_REDIS is not set');
    project.write({ 'everytest.config.ts': config('server: process.env.SERVER') });
    project.env.SERVER = address!;
    await ask(project, 'FLUSHALL');
  });

  test('leaves the keys of others alone, and none of its own', async ({ project }) => {
    await ask(project, '-n', '0', 'SET', 'cart', 'of somebody');
    await ask(project, '-n', '15', 'SET', 'cart', 'of somebody');
    project.write({ 'a.spec.ts': ALONE });
    expect((await project.check()).said).toContain('24 passed');
    await expect.poll(() => used(project)).toEqual([0, 15]);
    expect(await ask(project, '-n', '0', 'KEYS', '*')).toBe('cart');
    expect(await ask(project, '-n', '15', 'GET', 'cart')).toBe('of somebody');
  });

  test('shares it with another run', async ({ project }) => {
    project.write({ 'a.spec.ts': ALONE });
    const runs = await Promise.all([project.check(), project.check()]);
    for (const { said } of runs) expect(said).toContain('24 passed');
    await expect.poll(() => used(project)).toEqual([]);
  });

  test('says when no database is free', async ({ project }) => {
    for (let number = 1; number < 16; number++) await ask(project, '-n', String(number), 'SET', 'taken', 'yes');
    project.write({ 'a.spec.ts': ALONE });
    const { said } = await project.check('-g', 'test 10');
    expect(said).toContain('the server has no empty database left that nobody uses');
  });

  test('never shows a password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('fails', async ({ redis, terminal }) => {
  await redis.set('cart', 'mine');
  await terminal.run('redis-cli --no-auth-warning -u "$URL" GET cart', { env: { URL: await redis.address() } });
  await expect(terminal).toHaveExitCode(0);
  await expect(redis.key('cart')).toHaveValue('yours', { timeout: 100 });
});
test('cannot start', async ({ redis, terminal }) => {
  await terminal.run(['no-such-program', await redis.address()]);
});
`,
    });
    project.edit('everytest.config.ts', 'use: {', "use: { trace: 'on',");
    const { said } = await project.check('--reporter', 'list,json');
    expect(said).toContain('2 failed');
    expect(said).toContain(':***@');
    expect(said).toContain('string "cart"');
    expect(said).not.toContain(password);
    expect(await leaks(project, password)).toBe(0);
  });

  test('says where it is not, without the password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({ 'a.spec.ts': ALONE });
    project.env.SERVER = `redis://default:${password}@localhost:1/`;
    const nowhere = (await project.check('-g', 'test 10')).said;
    expect(nowhere).toContain('no connection to localhost:1');
    expect(nowhere).not.toContain(password);
    project.env.SERVER = address!.replace(password, 'wrong-word');
    const refused = (await project.check('-g', 'test 10')).said;
    expect(refused).toMatch(/WRONGPASS|authentication failed/i);
    expect(refused).not.toContain('wrong-word');
  });

  test('does what each step asks for, as redis-cli sees it', async ({ project }) => {
    project.env.SERVER = `${address!.replace(/\/$/, '')}/4`;
    const there = (...command: string[]) => ask(project, '-n', '4', ...command);
    project.write({
      'everytest.config.ts': config('url: process.env.SERVER'),
      'a.spec.ts': `import { test } from 'everytest';
test.describe.configure({ mode: 'serial' });
test('sets a text', async ({ redis }) => { await redis.set('greeting', 'hello'); });
test('sets a list', async ({ redis }) => { await redis.set('jobs', ['a', { n: 1 }]); });
test('sets a hash', async ({ redis }) => { await redis.set('cart', { items: 2 }); });
test('runs commands', async ({ redis }) => { await redis.run('INCRBY', 'visits', 3); await redis.run('RPUSH', 'log', 'x'); });
`,
    });
    const state = async () => {
      const seen = [await there('GET', 'greeting'), await there('LRANGE', 'jobs', '0', '-1'), await there('HGETALL', 'cart'), await there('GET', 'visits'), await there('LRANGE', 'log', '0', '-1')];
      // What is set again has to take the place of all this.
      await there('SET', 'greeting', 'old');
      await there('RPUSH', 'jobs', 'old');
      await there('HSET', 'cart', 'old', '1');
      return seen.join(' | ').replaceAll('\n', ',');
    };
    await provesSteps(project, 'everytest-redis', ['set', 'run'], {
      count: 4,
      once: 'hello | a,{"n":1} | items,2 | 3 | x',
      twice: 'hello | a,{"n":1} | items,2 | 6 | x,x',
      begin: () => there('FLUSHDB'),
      state,
    });
  });

  test('uses the one that is named, and empties it only when told to', async ({ project }) => {
    project.env.SERVER = `${address!.replace(/\/$/, '')}/3`;
    await ask(project, '-n', '3', 'SET', 'kept', 'yes');
    project.write({
      'everytest.config.ts': config('url: process.env.SERVER'),
      'a.spec.ts': `import { test, expect } from 'everytest';
test('sees it', async ({ redis }) => {
  await expect(redis.key('kept')).toHaveValue('yes');
  await redis.set('added', 1);
});
`,
    });
    expect((await project.check()).said).toContain('1 passed');
    expect((await ask(project, '-n', '3', 'KEYS', '*')).split('\n').sort()).toEqual(['added', 'kept']);
    project.write({ 'everytest.config.ts': config('fresh: true, url: process.env.SERVER') });
    expect((await project.check()).said).toContain('nothing at this key');
    expect(await ask(project, '-n', '3', 'KEYS', '*')).toBe('');
    await ask(project, '-n', '3', 'SET', 'kept', 'yes');
    expect((await checkWithout(project, 'everytest-redis', 'fresh')).said).toContain('1 passed');
    expect((await ask(project, '-n', '3', 'KEYS', '*')).split('\n').sort()).toEqual(['added', 'kept']);
  });
});

test('fails what is not so', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({ 'everytest.config.ts': config(`server: '${image}'`) });
  await provesMatchers(project, 'everytest-redis', 'redis', "await redis.set('cart', { of: 1, n: 2 }); await redis.set('visits', 12); await redis.run('RPUSH', 'jobs', 'ab', 'cd');", [
    "expect(redis.key('none')).toExist(SOON)",
    "expect(redis.key('cart')).not.toExist(SOON)",
    "expect(redis.key('cart')).toHaveValue({ of: 1 }, SOON)",
    "expect(redis.key('visits')).toHaveValue(1, SOON)",
    "expect(redis.key('visits')).toHaveValue(/^2/, SOON)",
    "expect(redis.key('visits')).not.toHaveValue(12, SOON)",
    "expect(redis.key('jobs')).toContain('a', SOON)",
    "expect(redis.key('cart')).toContain({ of: 2 }, SOON)",
    "expect(redis.key('jobs')).not.toContain('ab', SOON)",
    "expect(redis.key('cart')).toContain({ of: undefined }, SOON)",
    "expect(redis.key('none')).toHaveValue(undefined, SOON)",
    "expect(redis.key('jobs')).toHaveCount(1, SOON)",
    "expect(redis.keys('*')).toHaveCount(2, SOON)",
    "expect(redis.keys('*')).not.toHaveCount(3, SOON)",
  ]);
});
