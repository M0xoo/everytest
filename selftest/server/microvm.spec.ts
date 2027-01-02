// The machines of the plugin `aws`. What a run does with them is in cloud.spec.ts.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { place } from './aws';
import { Plugin } from './plugin';
import { ended, expect, lambda, removeMachines, started, test as base } from './team';

const test = base.extend<{ at: { folder: string; env: Record<string, string>; options: object; open: (more?: object) => Promise<Plugin>; log: () => string[] } }>({
  at: async ({ shape }, use) => {
    test.skip(shape !== 'aws', 'only AWS has them');
    const folder = mkdtempSync('/tmp/em-');
    const kept = await place();
    const door = await started(['node', join(__dirname, 'door.mjs'), folder], folder, {});
    const service = await lambda(folder);
    const plugins: Plugin[] = [];
    const options = { image: 'arn:aws:lambda:us-east-1:none:microvm-image:tests', table: kept.name, processor: 'arm64', memory: 4, start: 0, minute: 0, endpoint: service.address };
    await use({
      folder,
      env: kept.env,
      options,
      log: () => readFileSync(join(folder, 'machines.log'), 'utf8').trim().split('\n'),
      async open(more = {}) {
        const plugin = new Plugin('aws', kept.env);
        plugins.push(plugin);
        await plugin.ask('hello', { params: { protocol: 1 } });
        plugin.session = await plugin.ask('open', { params: { directory: folder, options: { ...options, ...more } } });
        return plugin;
      },
    });
    for (const plugin of plugins) plugin.child.kill();
    await ended(service.process);
    await ended(door.process);
    removeMachines(folder);
    rmSync(folder, { recursive: true, force: true });
  },
});

const start = { owner: 'me', name: 'one', seconds: 300, wants: {} };
const one = { owner: 'me', name: 'one' };

test('a machine is started once, whoever asks and however often', async ({ at }) => {
  const [a, b] = [await at.open(), await at.open()];
  const first = await Promise.allSettled([a.call('start', start), b.call('start', start)]);
  expect(first.some(({ status }) => status === 'fulfilled')).toBe(true);
  expect(await b.call('start', start)).toEqual({ is_on: true });
  expect(await a.call('list', { owner: 'me' })).toEqual(['one']);
  expect(await a.call('list', { owner: 'you' })).toEqual([]);
  const { url, headers } = await b.call('reach', one);
  expect(url).toMatch(/\/one$/);
  expect(Object.keys(headers).sort()).toEqual(['X-aws-proxy-auth', 'X-aws-proxy-port']);
  await a.call('stop', one);
  await b.call('stop', one);
  expect(await b.call('list', { owner: 'me' })).toEqual([]);
  expect(at.log()).toEqual(['start one 5', 'stop one']);
  await expect(a.call('reach', one)).rejects.toThrow('there is no such machine');
});

test('aws passes the checks of a plugin for machines', async ({ at, terminal }) => {
  test.setTimeout(180_000);
  const given = Object.entries(at.options).map(([name, value]) => `${name}=${value}`);
  const { stdout, stderr, exitCode } = await terminal.exec([process.env.EVERYTEST_UNDER_TEST!, 'plugin', 'check', 'aws', ...given], { cwd: at.folder, env: at.env });
  expect(stdout + stderr).not.toContain('✗');
  expect(stdout).toContain('On the machine, at the address of `reach`:');
  expect(exitCode).toBe(0);
  // The one that nobody stopped.
  expect(at.log().join('\n')).toMatch(/^over check/m);
});

test('one of which nobody heard whether it started is ended all the same', async ({ at }) => {
  const plugin = await at.open();
  writeFileSync(join(at.folder, 'mute'), '');
  await expect(plugin.call('start', start)).rejects.toThrow('lambda is busy: 500');
  rmSync(join(at.folder, 'mute'));
  expect(await plugin.call('list', { owner: 'me' })).toEqual(['one']);
  await plugin.call('stop', one);
  expect(at.log()).toEqual(['start one 5', 'stop one']);
  expect(await plugin.call('list', { owner: 'me' })).toEqual([]);
});

test('what AWS does not start leaves nothing', async ({ at }) => {
  const plugin = await at.open({ image: 'arn:aws:lambda:us-east-1:none:microvm-image:other' });
  await expect(plugin.call('start', start)).rejects.toThrow('AWS answers 404: there is no such image');
  expect(await plugin.call('list', { owner: 'me' })).toEqual([]);
});

test('a machine starts from the version of the image that it is told', async ({ at }) => {
  const plugin = await at.open({ 'image-version': '2.0' });
  await plugin.call('start', start);
  const other = await at.open({ 'image-version': '3.0' });
  await expect(other.call('start', { ...start, name: 'two' })).rejects.toThrow('there is no version 3.0');
  await plugin.call('stop', one);
});

test('says which wish it cannot meet', async ({ at }) => {
  const plugin = await at.open();
  for (const [wants, why] of [
    [{ system: 'macos' }, 'have linux, not macos'],
    [{ processor: 'x64' }, 'have the processor arm64, not x64'],
    [{ memory: 8 }, 'have 4 GB, not 8'],
    [{ region: 'eu-north-1' }, 'are in us-east-1, not in eu-north-1'],
    [{ labels: ['gpu'] }, 'has the label gpu'],
  ] as const)
    await expect(plugin.call('start', { ...start, wants })).rejects.toThrow(why);
  expect(await plugin.call('start', { ...start, wants: { system: 'linux', processor: 'arm64', memory: 4, region: 'us-east-1' } })).toEqual({ is_on: false });
  await plugin.call('stop', one);
});
