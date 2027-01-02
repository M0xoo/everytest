// RabbitMQ: a server that runs, and one in a container.
import { expect, test } from '../project';
import { checkWithout, provesMatchers } from './outside';
import { containers, gone, has, killed, leaks } from './shared';

const address = process.env.SELFTEST_RABBITMQ;
const image = process.env.SELFTEST_RABBITMQ_IMAGE ?? 'rabbitmq:4';
const management = 'http://127.0.0.1:15699';

const config = (options: string) => `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 4, timeout: 60_000, use: { rabbitmqOptions: { ${options} } } });
`;

const ALONE = `import { test, expect } from 'everytest';
test.describe.configure({ mode: 'parallel' });
for (let i = 0; i < 24; i++) test('test ' + i, async ({ rabbitmq }) => {
  await rabbitmq.declare('jobs');
  await expect(rabbitmq.published('jobs')).toBeEmpty();
  await rabbitmq.publish('jobs', { of: i });
  await expect(rabbitmq.published('jobs')).toHaveMessages([{ of: i }]);
});
`;

const HOLDS = `import { test, expect } from 'everytest';
import { writeFileSync } from 'node:fs';
test('holds', async ({ rabbitmq }) => {
  await rabbitmq.declare('jobs');
  writeFileSync('open', '');
  await expect(rabbitmq.published('jobs')).toHaveCount(1, { timeout: 50_000 });
});
`;

const WAITS = `import { test, expect } from 'everytest';
test('waits', async ({ rabbitmq, terminal }) => {
  await rabbitmq.declare('jobs');
  const env = { URL: await rabbitmq.address() };
  let waited = 0;
  for (let i = 0; i < 8; i++) {
    const write = terminal.exec(['sh', '-c', \`sleep 0.1; amqp-publish -u "$URL" -r jobs -b '{"n":\${i}}'; perl -MTime::HiRes=time -e 'print int(time * 1000)'\`], { env });
    await expect(rabbitmq.published('jobs')).toContainMessage({ n: i });
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim());
  }
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(800);
});
`;

const MANAGES = `import { test, expect } from 'everytest';
test('asks the management plugin', async ({ rabbitmq }) => {
  const { origin, username, password } = new URL(await rabbitmq.management());
  const headers = { authorization: 'Basic ' + btoa(username + ':' + password) };
  const hosts = await (await fetch(origin + '/api/vhosts', { headers })).json();
  expect(hosts.map(({ name }) => name)).toContain(new URL(await rabbitmq.address()).pathname.slice(1));
});
`;

/** The names of the virtual hosts. */
async function hosts(project) {
  const { username, password } = new URL(address!);
  const { stdout } = await project.run(['curl', '-sf', '-u', `${username}:${password}`, `${management}/api/vhosts`]);
  return JSON.parse(stdout).map(({ name }) => name).sort();
}

for (const [name, server] of [['a container', image], ['a server that runs', address]] as const) {
  test.describe(name, () => {
    test.beforeEach(async ({ project }) => {
      test.skip(!server, 'SELFTEST_RABBITMQ is not set');
      test.skip(server === image && !(await has(project, 'docker')), 'docker is not installed');
      project.write({ 'everytest.config.ts': config(`server: '${server}'${server === address ? `, management: '${management}'` : ''}`) });
    });

    test('gives every test a virtual host of its own', async ({ project }) => {
      project.write({ 'a.spec.ts': ALONE });
      const { said, exitCode } = await project.check();
      expect(said).toContain('24 passed');
      expect(exitCode).toBe(0);
    });

    test('sees at once what an app sends', async ({ project }) => {
      project.write({ 'a.spec.ts': WAITS });
      expect((await project.check()).said).toContain('1 passed');
    });

    test('says where the management plugin is', async ({ project }) => {
      project.write({ 'a.spec.ts': MANAGES });
      expect((await project.check()).said).toContain('1 passed');
    });
  });
}

test('a container goes away with a plugin that is killed', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  // That of the test before may still be going away.
  await gone(project, () => containers(project), 30_000);
  project.write({ 'everytest.config.ts': config(`server: '${image}'`), 'a.spec.ts': HOLDS });
  const run = killed(project, 'everytest-rabbitmq');
  await expect.poll(() => containers(project), { timeout: 60_000 }).not.toBe('');
  expect((await run).said).toContain('the rabbitmq plugin failed');
  await gone(project, () => containers(project), 30_000);
});

test.describe('on a server that runs', () => {
  test.describe.configure({ mode: 'serial' });
  test.beforeEach(async ({ project }) => {
    test.skip(!address, 'SELFTEST_RABBITMQ is not set');
    project.write({ 'everytest.config.ts': config(`server: process.env.SERVER, management: '${management}'`) });
    project.env.SERVER = address!;
  });

  test('leaves nothing of a run that was killed, and the virtual hosts of others alone', async ({ project }) => {
    const { username, password } = new URL(address!);
    const make = (name: string, description: string) => project.run(['curl', '-sf', '-u', `${username}:${password}`, '-X', 'PUT', '-H', 'content-type: application/json', '-d', JSON.stringify({ description }), `${management}/api/vhosts/${name}`]);
    const now = Math.floor(Date.now() / 1000);
    await make('everytest_0123456789abcdef_0', String(now - 600));
    // It may be of a run that has just begun.
    await make('everytest_fedcba9876543210_0', String(now));
    await make('everytest_of_somebody', String(now - 600));
    project.write({ 'a.spec.ts': ALONE });
    expect((await project.check()).said).toContain('24 passed');
    await expect.poll(() => hosts(project), { timeout: 20_000 }).toEqual(['/', 'everytest_fedcba9876543210_0', 'everytest_of_somebody']);
  });

  test('misses no message when two runs make virtual hosts at the same time', async ({ project }) => {
    project.write({ 'a.spec.ts': ALONE.replace('i < 24', 'i < 100') });
    const runs = await Promise.all([project.check('--workers', '8'), project.check('--workers', '8')]);
    for (const { said } of runs) expect(said).toContain('100 passed');
  });

  test('does what each step asks for, as another client sees it', async ({ project }) => {
    const { username, password } = new URL(address!);
    // The virtual host is there only as long as the test, which holds on until all was read.
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
import { existsSync, writeFileSync } from 'node:fs';
const until = (file) => expect.poll(() => existsSync(file), { timeout: 50_000 }).toBe(true);
test('sends', async ({ rabbitmq }) => {
  writeFileSync('address', await rabbitmq.address());
  await until('ready');
  for (let time = 0; time < 2; time++) {
    await rabbitmq.declare('jobs');
    await rabbitmq.publish('mails', { n: 1 });
    await rabbitmq.publish({ exchange: 'amq.topic', key: 'order.paid' }, 'paid');
  }
  writeFileSync('sent', '');
  await until('read');
});
`,
    });
    /** Runs the test, and says which queues there are and what is in that for mails. */
    const outside = async (check) => {
      await project.run(['rm', '-f', 'address', 'ready', 'sent', 'read']);
      const run = check();
      await expect.poll(() => project.has('address'), { timeout: 60_000 }).toBe(true);
      const url = project.read('address');
      const host = new URL(url).pathname.slice(1);
      const api = async (...rest: string[]) => {
        const { stdout, stderr, exitCode } = await project.run(['curl', '-sSf', '-u', `${username}:${password}`, '-H', 'content-type: application/json', ...rest]);
        expect(exitCode, stderr).toBe(0);
        return stdout;
      };
      await api('-X', 'PUT', '-d', '{"durable":true}', `${management}/api/queues/${host}/mails`);
      await api('-d', '{"routing_key":"order.*"}', `${management}/api/bindings/${host}/e/amq.topic/q/mails`);
      project.write({ ready: '' });
      await expect.poll(() => project.has('sent'), { timeout: 60_000 }).toBe(true);
      const queues = JSON.parse(await api(`${management}/api/queues/${host}`)).map(({ name }) => name).sort();
      const messages: string[] = [];
      for (;;) {
        const { stdout, exitCode } = await project.run(['amqp-get', '-u', url, '-q', 'mails']);
        if (exitCode) break;
        messages.push(stdout.trim());
      }
      project.write({ read: '' });
      expect((await run).said).toContain('1 passed');
      return { queues: queues.filter((name) => !name.startsWith('amq.')), messages };
    };
    expect(await outside(() => project.check())).toEqual({ queues: ['jobs', 'mails'], messages: ['{"n":1}', 'paid', '{"n":1}', 'paid'] });
    expect((await outside(() => checkWithout(project, 'everytest-rabbitmq', 'declare'))).queues).toEqual(['mails']);
    expect((await outside(() => checkWithout(project, 'everytest-rabbitmq', 'publish'))).messages).toEqual([]);
  });

  test('never shows a password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('fails', async ({ rabbitmq, terminal }) => {
  await rabbitmq.management();
  await rabbitmq.declare('jobs');
  await rabbitmq.publish('jobs', { of: 'mine' });
  await terminal.run('amqp-get -u "$URL" -q jobs', { env: { URL: await rabbitmq.address() } });
  await expect(terminal).toHaveExitCode(0);
  await expect(rabbitmq.published('jobs')).toContainMessage({ of: 'yours' }, { timeout: 100 });
});
test('cannot start', async ({ rabbitmq, terminal }) => {
  await terminal.run(['no-such-program', await rabbitmq.address()]);
});
`,
    });
    project.edit('everytest.config.ts', 'use: {', "use: { trace: 'on',");
    const { said } = await project.check('--reporter', 'list,json');
    expect(said).toContain('2 failed');
    expect(said).toContain(':***@');
    expect(said).toContain('jobs: {"of":"mine"}');
    expect(said).not.toContain(password);
    expect(await leaks(project, password)).toBe(0);
  });

  test('says where it is not, without the password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({ 'a.spec.ts': ALONE, 'everytest.config.ts': config("server: process.env.SERVER, management: 'http://localhost:1'") });
    const nowhere = (await project.check('-g', 'test 10')).said;
    expect(nowhere).toContain('no connection to the management plugin at localhost:1');
    expect(nowhere).not.toContain(password);
    project.write({ 'everytest.config.ts': config(`server: process.env.SERVER, management: '${management}'`) });
    project.env.SERVER = address!.replace(password, 'wrong-word');
    const refused = (await project.check('-g', 'test 10')).said;
    expect(refused).toContain('refused the user');
    expect(refused).not.toContain('wrong-word');
  });
});

test('fails what is not so', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  project.write({ 'everytest.config.ts': config(`server: '${image}'`) });
  await provesMatchers(project, 'everytest-rabbitmq', 'rabbitmq', `await rabbitmq.declare('jobs'); await rabbitmq.declare('none'); await rabbitmq.publish('jobs', { n: 1, to: 'ada' }); await rabbitmq.publish('jobs', 'paid');
  await expect.poll(() => rabbitmq.published('jobs').count()).toBe(2);`, [
    "expect(rabbitmq.published('jobs')).toHaveCount(1, SOON)",
    "expect(rabbitmq.published('jobs')).not.toHaveCount(2, SOON)",
    "expect(rabbitmq.published('jobs')).toBeEmpty(SOON)",
    "expect(rabbitmq.published('none')).not.toBeEmpty(SOON)",
    "expect(rabbitmq.published('jobs')).toHaveMessages([{ n: 1 }], SOON)",
    "expect(rabbitmq.published('jobs')).toHaveMessages(['paid', { n: 1 }], SOON)",
    "expect(rabbitmq.published('jobs')).not.toHaveMessages([{ n: 1 }, 'paid'], SOON)",
    "expect(rabbitmq.published('jobs')).toContainMessage({ n: 1, to: 'bob' }, SOON)",
    "expect(rabbitmq.published('jobs')).toContainMessage('pai', SOON)",
    "expect(rabbitmq.published('jobs')).toContainMessage(/^aid/, SOON)",
    "expect(rabbitmq.published('jobs')).not.toContainMessage({ n: 1 }, SOON)",
    "expect(rabbitmq.published('jobs')).toContainMessage({ to: undefined }, SOON)",
    "expect(rabbitmq.published('jobs')).toHaveMessages([{ to: undefined }, 'paid'], SOON)",
  ]);
});
