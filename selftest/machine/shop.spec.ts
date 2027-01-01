// A shop with a server and a browser, whose tests run in a machine for each run.
import { execFileSync, spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, rmSync, symlinkSync } from 'node:fs';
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
  // Studio finds the run here, with the name of the project here.
  const [run, ...others] = project.runs();
  expect(others).toEqual([]);
  expect(run.events[0]).toMatchObject({ event: 'run', root: project.directory, place: 'vm' });
  expect(project.read(`.everytest/runs/${run.name}/sources/shop.spec.ts.txt`)).toBe(project.read('shop.spec.ts'));
  expect(JSON.stringify(run.events)).not.toContain('made-for-this-test');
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
  const SSH = join(__dirname, '../remote/machine.sh');

  // It is this one with another home, over an SSH server of its own.
  test.beforeEach(({ project, machines }) => {
    execFileSync(SSH, ['start', project.at('box')]);
    const [kept, there] = [join(machines.cache, 'everytest/machines'), project.at('box/my home/.cache/everytest')];
    for (const folder of [kept, there]) mkdirSync(folder, { recursive: true });
    symlinkSync(kept, join(there, 'machines'));
    project.write({ 'bin/ssh': `#!/bin/sh\nexec /usr/bin/ssh -F "${project.at('box/ssh_config')}" "$@"\n` });
    chmodSync(project.at('bin/ssh'), 0o755);
    Object.assign(project.env, { CI: null, PATH: `${project.at('bin')}:${process.env.PATH}`, XDG_CACHE_HOME: join(machines.cache, 'here') });
  });
  test.afterEach(async ({ project, machines }) => {
    execFileSync(SSH, ['stop', project.at('box')]);
    // The way there to its machines is in the project, which is removed next.
    await expect.poll(() => machines.left(), { timeout: 10_000 }).toEqual([]);
  });

  test('sets up once there, and says when the connection is gone', async ({ project, check, machines }) => {
    const first = await check('--on', 'ssh://box', 'shop.spec');
    expect(first.said).toContain('started for this run alone on ssh://box');
    expect(first.said).toContain('1 passed');
    expect(first.said).toContain('Set up in');
    expect(JSON.parse(project.read('report.json')).stats.expected).toBe(1);
    const second = await check('--on', 'ssh://box', 'shop.spec');
    expect(second.said).toContain('1 passed');
    expect(second.said).not.toContain('Setting up');
    // Here is nothing of the machine, and there nothing outside of it.
    expect(existsSync(join(machines.cache, 'here/everytest/machines'))).toBe(false);
    expect(project.has('box/my home/everytest')).toBe(false);

    await expect.poll(() => machines.left()).toEqual([]);
    const third = check('--on', 'ssh://box', 'slow.spec');
    await expect.poll(() => running('firecracker').length, { timeout: 60_000 }).toBe(1);
    await new Promise((resolve) => setTimeout(resolve, 5000));
    execFileSync('pkill', ['-KILL', '-f', `[s]sh -F ${project.at('box/ssh_config')}`]);
    const { said, exitCode } = await third;
    expect(said).toContain('the run did not end, as its sandbox is gone');
    expect(said).not.toContain('failed');
    expect(exitCode).toBe(1);
  });

  test('a service that would start beside its sandbox is refused, before anything starts', async ({ project, check }) => {
    project.edit('everytest.yml', '  setup:\n', '  services:\n    cache: { redis: 8 }\n  setup:\n');
    const { said, exitCode } = await check('--on', 'ssh://box', 'shop.spec');
    expect(said).toContain('the service `cache` of everytest.yml starts beside the sandbox `vm`, and cannot be started on ssh://box yet');
    expect(said).not.toContain('Setting up:');
    expect(running('firecracker')).toEqual([]);
    expect(exitCode).toBe(1);
  });

  test('nothing stays there when the command gets SIGKILL', async ({ project }) => {
    const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env }).filter(([, value]) => value != null));
    const run = spawn(everytest, ['check', '--on', 'ssh://box', 'slow.spec'], { cwd: project.directory, env: env as any, stdio: 'inherit' });
    await expect.poll(() => running('firecracker').length, { timeout: 300_000 }).toBe(1);
    await new Promise((resolve) => setTimeout(resolve, 3000));
    run.kill('SIGKILL');
  });
});
