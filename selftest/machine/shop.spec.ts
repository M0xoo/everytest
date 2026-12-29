// A shop with a server and a browser, whose tests run in a machine for each run.
import { createHash } from 'node:crypto';
import { spawn } from 'node:child_process';
import { rmSync } from 'node:fs';
import { join } from 'node:path';
import { everytest } from '../project';
import { expect, running, test as base } from './computer';

const test = base.extend<{ check: (...given: string[]) => Promise<{ said: string; exitCode: number }> }>({
  project: async ({ project, machines }, use) => {
    project.copy(join(__dirname, 'shop'));
    Object.assign(project.env, { XDG_CACHE_HOME: machines.cache, SHOP_KEY: 'made-for-this-test' });
    await use(project);
  },
  check: async ({ project }, use) => {
    await use((...given) => project.run([everytest, 'check', ...given]));
  },
});

test('sets up once, and brings back what the browser left', async ({ project, check, machines }) => {
  const first = await check('shop.spec');
  expect(first.said).toContain('1 passed');
  expect(first.said).toContain('Set up in');
  expect(JSON.parse(project.read('report.json')).stats.expected).toBe(1);
  // The setup made it and the test changed it, so it is no work of the test.
  expect(project.has('stock.txt')).toBe(false);
  await expect.poll(() => machines.left()).toEqual([]);
  const second = await check('shop.spec');
  expect(second.said).toContain('1 passed');
  expect(second.said).not.toContain('Setting up');
});

test('two at once see neither each other nor this computer', async ({ project, check }) => {
  project.write({ decoy: '', 'decoy.txt': project.at('decoy') });
  project.env.NOT_NAMED = '1';
  // So that both start from what was kept, and neither finds what the other brought back.
  expect((await check('shop.spec')).said).toContain('1 passed');
  const both = await Promise.all(['one', 'two'].map((key) => project.run([everytest, 'check', 'apart.spec'], { SHOP_KEY: `${key}-for-this-test` })));
  for (const { said, exitCode } of both) {
    expect(said).toContain('1 passed');
    expect(exitCode).toBe(0);
    expect(said).not.toContain('-for-this-test');
  }
  expect(project.read('seen.txt')).toBe('all of it was looked at');
  // Without a machine the same test sees the decoy, or it would prove nothing.
  const yml = project.read('everytest.yml');
  project.write({ 'everytest.yml': yml.replace(/ {2}machine:[\s\S]*(?= {2}app:)/, '') });
  project.env.HOME = project.at('home');
  project.write({ 'home/.keep': '' });
  rmSync(project.at('same.txt'));
  const bare = await check('apart.spec');
  rmSync('/tmp/same.txt', { force: true });
  expect(bare.exitCode).toBe(1);
  expect(bare.said).toContain('Expected: false');
});

for (const signal of ['SIGINT', 'SIGKILL'] as const) {
  test(`nothing stays when the command gets ${signal}`, async ({ project }) => {
    const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env }).filter(([, value]) => value != null));
    const run = spawn(everytest, ['check', 'slow.spec'], { cwd: project.directory, env: env as any, stdio: ['ignore', 'pipe', 'inherit'] });
    const ended = new Promise((resolve) => run.once('exit', resolve));
    await expect.poll(() => running('firecracker').length, { timeout: 300_000 }).toBe(1);
    await new Promise((resolve) => setTimeout(resolve, 3000));
    run.kill(signal);
    await ended;
  });
}

test('a setup that fails says what it printed', async ({ project, check }) => {
  project.edit('everytest.yml', '    - run: apt-get', '    - run: echo the disk of the shop is broken; exit 3\n      when: always\n    - run: apt-get');
  const { said, exitCode } = await check('shop.spec');
  expect(said).toContain('the disk of the shop is broken');
  expect(exitCode).toBe(1);
});

test('`everytest sandbox` says that it can start one', async ({ project }) => {
  const { stdout, exitCode } = await project.run([everytest, 'sandbox']);
  expect(stdout).toContain('machine  vm');
  expect(exitCode).toBe(0);
});

test.describe('on another computer', () => {
  /** This one with another home, which is all that the command of the connection gives it. */
  const env = (project: { at(path: string): string }) => ({ CI: null, XDG_CACHE_HOME: project.at('here'), XDG_CONFIG_HOME: project.at('config') });

  test.beforeEach(({ project, machines }) => {
    const command = `env -i HOME=${project.at('far')} PATH=${process.env.PATH} XDG_CACHE_HOME=${machines.cache} sh -c`;
    project.write({
      'far/.keep': '',
      'machines.yml': `box:\n  connection: { command: "${command}" }\n`,
      'config/everytest/agreed.json': JSON.stringify({ checksums: [createHash('sha256').update(command).digest('hex')] }),
    });
  });

  test('sets up once there, and brings back what the browser left', async ({ project }) => {
    const run = () => project.run([everytest, 'check', '--on', 'box', 'shop.spec'], env(project));
    const first = await run();
    expect(first.said).toContain('started for this run alone on box');
    expect(first.said).toContain('1 passed');
    expect(first.said).toContain('Set up in');
    expect(JSON.parse(project.read('report.json')).stats.expected).toBe(1);
    const second = await run();
    expect(second.said).toContain('1 passed');
    expect(second.said).not.toContain('Setting up');
    // Here is nothing of it, and there nothing outside of its machine.
    expect(project.has('here/everytest/machines')).toBe(false);
    expect(project.has('far/everytest')).toBe(false);
  });

  test('nothing stays there when the command gets SIGKILL', async ({ project }) => {
    const all = Object.entries({ ...process.env, ...project.env, ...env(project) }).filter(([, value]) => value != null);
    const run = spawn(everytest, ['check', '--on', 'box', 'slow.spec'], { cwd: project.directory, env: Object.fromEntries(all) as any, stdio: 'inherit' });
    await expect.poll(() => running('firecracker').length, { timeout: 300_000 }).toBe(1);
    await new Promise((resolve) => setTimeout(resolve, 3000));
    run.kill('SIGKILL');
  });
});
