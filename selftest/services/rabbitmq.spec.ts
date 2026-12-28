// RabbitMQ: a server that runs, and one in a container.
import { expect, test } from '../project';
import { containers, has, killed, leaks } from './shared';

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
    const write = terminal.exec(['sh', '-c', \`sleep 0.1; amqp-publish -u "$URL" -r jobs -b '{"n":\${i}}'; date +%s%3N\`], { env });
    await expect(rabbitmq.published('jobs')).toContainMessage({ n: i });
    const seen = Date.now();
    waited += seen - Number((await write).stdout.trim());
  }
  console.log('waited ' + waited);
  expect(waited).toBeLessThan(800);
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
  });
}

test('a container goes away with a plugin that is killed', async ({ project }) => {
  test.skip(!(await has(project, 'docker')), 'docker is not installed');
  // That of the test before may still be going away.
  await expect.poll(() => containers(project), { timeout: 30_000 }).toBe('');
  project.write({ 'everytest.config.ts': config(`server: '${image}'`), 'a.spec.ts': HOLDS });
  const run = killed(project, 'everytest-rabbitmq');
  await expect.poll(() => containers(project), { timeout: 60_000 }).not.toBe('');
  expect((await run).said).toContain('the rabbitmq plugin failed');
  await expect.poll(() => containers(project), { timeout: 30_000 }).toBe('');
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

  test('never shows a password', async ({ project }) => {
    const { password } = new URL(address!);
    project.write({
      'a.spec.ts': `import { test, expect } from 'everytest';
test('fails', async ({ rabbitmq, terminal }) => {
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
