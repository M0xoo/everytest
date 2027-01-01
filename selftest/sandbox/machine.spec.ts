// What EveryTest asks of a plugin for sandboxes, and what it says when that one cannot do it.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, expect, Shop, test as base } from './shop';

const PLUGIN = readFileSync(join(__dirname, 'rooms.mjs'), 'utf8');

const test = base.extend<{ asked: () => string[] }>({
  shop: async ({ shop, project }, use) => {
    shop.write({ 'rooms.mjs': PLUGIN });
    shop.edit('everytest.yml', 'sandbox:\n', `sandbox:\n  machine: { plugin: ./rooms.mjs, folder: ${shop.seen} }\n`);
    shop.env.XDG_CONFIG_HOME = project.at('config');
    // As if somebody had agreed to it in a terminal.
    const checksums = [createHash('sha256').update(PLUGIN).digest('hex')];
    project.write({ 'config/everytest/agreed.json': JSON.stringify({ checksums }) });
    await use(shop);
  },
  asked: async ({ project }, use) => {
    await use(() => project.read('seen/asked').trim().split('\n'));
  },
});

const without = (shop: Shop, what: string) => shop.edit('everytest.yml', 'rooms.mjs,', `rooms.mjs, without: ${what},`);

test('sets up once, and later runs go on from there', async ({ shop, project, asked }) => {
  const first = await shop.check();
  expect(first.said).toContain('1 passed');
  expect(first.exitCode).toBe(0);
  expect(project.read('shop/left.txt')).toBe('from the test');
  expect(asked()).toEqual(['open from', 'open', 'keep', 'closed', 'open from', 'closed']);
  shop.edit('a.spec.ts', ".toBe('x')", ".toBe('xx')");
  const second = await shop.check();
  expect(second.said).toContain('1 passed');
  expect(second.said).not.toContain('Setting up');
  expect(asked().slice(6)).toEqual(['open from', 'closed']);
  expect(shop.setups()).toBe(1);
  await expect.poll(() => shop.left()).toEqual([]);
});

test('a sandbox may take long to start, and what it says until then is shown', async ({ shop }) => {
  test.setTimeout(120_000);
  without(shop, 'speed');
  const { said, exitCode } = await shop.check();
  for (const part of [1, 7]) expect(said.split(`Downloading part ${part}\n`)).toHaveLength(2);
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
});

test('does the setup again in a fresh one when its files have changed', async ({ shop, asked }) => {
  await shop.check();
  shop.write({ lock: '2' });
  const { said, exitCode } = await shop.check();
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect(asked().slice(6)).toEqual(['open from', 'open', 'keep', 'closed', 'open from', 'closed']);
  expect(shop.setups()).toBe(2);
});

test('a second project of the same repository has a setup of its own', async ({ shop, project }) => {
  // The plugin goes on in the machine it kept, where the order of the run before is still there.
  shop.edit('a.spec.ts', ".toBe('x')", '.toMatch(/^x+$/)');
  // In a folder without what the tests write from inside to look at from outside.
  await project.run(['sh', '-c', 'mkdir repository && cp -R shop repository/shop && cp -R shop repository/other && git init -q repository']);
  const check = async (name: string) =>
    (await project.run(['sh', '-c', `cd repository/${name} && exec "$0" check`, everytest], shop.env)).said;
  const other = () => check('other');
  expect(await check('shop')).toContain('1 passed');
  expect(await other()).toContain('Setting up: ');
  const again = await other();
  expect(again).toContain('1 passed');
  expect(again).not.toContain('Setting up');
  expect(shop.setups()).toBe(2);
});

test('goes on in the same one when the plugin cannot keep any', async ({ shop, asked }) => {
  without(shop, 'keep');
  const { said, exitCode } = await shop.check();
  expect(said).toContain('1 passed');
  expect(exitCode).toBe(0);
  expect(asked()).toEqual(['open from', 'open', 'closed']);
  expect(shop.setups()).toBe(1);
});

test('a setup that fails is not kept', async ({ shop, asked }) => {
  shop.edit('everytest.yml', "printf '' > orders", 'echo no such package >&2; exit 7');
  const { said, exitCode } = await shop.check();
  expect(said).toContain('failed (exit status: 7), so no test ran:\n    no such package');
  expect(exitCode).toBe(1);
  expect(asked()).toEqual(['open from', 'open', 'closed']);
});

test('a sandbox that is still starting is cleaned up after Ctrl-C', async ({ shop, project, asked }) => {
  without(shop, 'haste');
  const env = Object.fromEntries(Object.entries({ ...process.env, ...project.env, ...shop.env }).filter(([, value]) => value != null));
  const running = spawn(everytest, ['check'], { cwd: shop.directory, env: env as any, stdio: 'ignore' });
  const ended = new Promise((resolve) => running.on('exit', resolve));
  await expect.poll(() => project.has('seen/asked') && asked().at(-1), { timeout: 30_000 }).toBe('start');
  running.kill('SIGINT');
  await ended;
  expect(asked().at(-1)).toBe('cleaned up');
});

test('a sandbox that ends in the middle ends the run, and fails no test', async ({ shop }) => {
  shop.edit('a.spec.ts', "  writeFileSync('left.txt'", "  writeFileSync(process.env.SEEN + '/over', '');\n  await new Promise(() => {});\n  writeFileSync('left.txt'");
  const { said, exitCode } = await shop.check();
  expect(said).toContain('the run did not end, as its sandbox is gone: it reached its limit');
  expect(said).not.toContain('failed');
  expect(exitCode).toBe(1);
  await expect.poll(() => shop.left()).toEqual([]);
});

test('says why there can be no sandbox, and runs nothing instead', async ({ shop }) => {
  without(shop, 'virtualization');
  const { said, exitCode } = await shop.check();
  expect(said).toContain('everytest.yml asks for: this computer offers no virtualization');
  expect(said).not.toContain('What was kept');
  expect(exitCode).toBe(1);
  expect(shop.setups()).toBe(0);
  expect(shop.servers()).toEqual([]);
});

test('`everytest sandbox` says why there can be no sandbox, and starts none', async ({ shop, asked }) => {
  const fine = await shop.run(['sandbox']);
  expect(fine.said).toContain('machine  ./rooms.mjs');
  expect(fine.said).not.toContain('no such machine');
  expect(fine.exitCode).toBe(0);
  without(shop, 'kvm');
  const { said, exitCode } = await shop.run(['sandbox']);
  expect(said).toContain('There can be no such machine here, so no test would run: you may not use /dev/kvm');
  expect(exitCode).toBe(1);
  expect(asked()).toEqual(['open', 'closed', 'open', 'closed']);
  expect(shop.setups()).toBe(0);
});

test('a plugin that only connects is no sandbox', async ({ shop }) => {
  const { said, exitCode } = await shop.run(['check'], { ROOMS_KINDS: 'connection' });
  expect(said).toContain('the plugin ./rooms.mjs is no sandbox');
  expect(exitCode).toBe(1);
  expect(shop.setups()).toBe(0);
});

test('nor is one that takes the name of a kept machine without a word', async ({ shop, project }) => {
  const made = await shop.run(['plugin', 'new', 'connection', 'tunnel.mjs']);
  expect(made.exitCode).toBe(0);
  shop.edit('tunnel.mjs', "    options: [{ name: 'host', description: 'The machine' }],\n", '');
  shop.edit('everytest.yml', './rooms.mjs', './tunnel.mjs');
  const checksums = [createHash('sha256').update(project.read('shop/tunnel.mjs')).digest('hex')];
  project.write({ 'config/everytest/agreed.json': JSON.stringify({ checksums }) });
  const { said, exitCode } = await shop.check();
  expect(said).toContain('the plugin ./tunnel.mjs is no sandbox');
  expect(exitCode).toBe(1);
  expect(shop.setups()).toBe(0);
  expect(shop.servers()).toEqual([]);
});

test('a plugin of the project starts no sandbox on another machine', async ({ shop }) => {
  const { said, exitCode } = await shop.check('--on', 'ssh://box');
  expect(said).toContain('asks for the sandbox `./rooms.mjs`, which is a file on this computer');
  expect(said).toContain('can start one on ssh://box');
  expect(exitCode).toBe(1);
});

test('a coding agent gets the same answer for a sandbox on another machine', async ({ shop }) => {
  const calls = [
    { method: 'initialize', id: 1, params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'selftest', version: '1' } } },
    { method: 'notifications/initialized' },
    { method: 'tools/call', id: 2, params: { name: 'run_tests', arguments: { on: 'ssh://box' } } },
  ];
  const { stdout } = await shop.ask(calls.map((call) => JSON.stringify({ jsonrpc: '2.0', ...call })).join('\n'));
  expect(stdout).toContain('asks for the sandbox `./rooms.mjs`, which is a file on this computer');
  expect(shop.setups()).toBe(0);
});

test('says why there can be no sandbox on another machine, and runs nothing instead', async ({ shop, project }) => {
  const command = 'echo the box is on holiday >&2; exit 1; :';
  shop.edit('everytest.yml', './rooms.mjs', 'vm');
  shop.write({ 'machines.yml': `box:\n  connection: { command: "${command}" }\n` });
  project.write({ 'config/everytest/agreed.json': JSON.stringify({ checksums: [createHash('sha256').update(command).digest('hex')] }) });
  const { said, exitCode } = await shop.check('--on', 'box');
  expect(said).toContain('cannot run tests in the sandbox `vm`');
  expect(said.split('the box is on holiday')).toHaveLength(2);
  expect(said).toContain('Without `machine` there, they run on box itself');
  expect(exitCode).toBe(1);
  expect(shop.setups()).toBe(0);
});
