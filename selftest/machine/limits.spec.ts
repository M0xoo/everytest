// What a machine may not reach or use up, asked of the plugin itself.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { networkInterfaces } from 'node:os';
import { expect, test as base } from './computer';
import { Plugin } from './plugin';

const test = base.extend<{ plugin: Plugin }, { ready: void }>({
  ready: [
    async ({ machines }, use) => {
      const plugin = new Plugin(machines.cache);
      const session = await plugin.open();
      const { code, said } = await plugin.run(session, 'apt-get -qq update && apt-get -qq install -y curl ca-certificates > /dev/null && echo kept > /root/file');
      expect(code, said).toBe(0);
      await plugin.keep(session, 'ready');
      await plugin.end();
      await use();
    },
    { scope: 'worker' },
  ],
  plugin: async ({ machines, ready }, use) => {
    const plugin = new Plugin(machines.cache);
    await use(plugin);
    if (plugin.process.exitCode === null && plugin.process.signalCode === null) await plugin.end();
  },
});

test('reaches the internet, but no address of this computer or its cloud', async ({ plugin }) => {
  const decoy = createServer((_, response) => response.end('decoy')).listen(0, '0.0.0.0');
  await new Promise((resolve) => decoy.once('listening', resolve));
  const { port } = decoy.address() as AddressInfo;
  const own = Object.values(networkInterfaces()).flat().find((one) => one?.family === 'IPv4' && !one.internal)!.address;
  // It answers here, or its silence there would say nothing.
  expect(await (await fetch(`http://${own}:${port}`)).text()).toBe('decoy');
  const machine = await plugin.open({ from: 'ready' });
  expect((await plugin.run(machine, "curl -sS -o /dev/null -w '%{http_code}' https://github.com/")).out).toBe('200');
  for (const place of [`${own}:${port}`, `127.0.0.1:${port}`, '169.254.169.254/metadata/instance']) {
    const { out, code } = await plugin.run(machine, `curl -sS -m 5 http://${place}`);
    expect(out).toBe('');
    expect(code).not.toBe(0);
  }
  decoy.close();
});

test('reaches nothing with the network off', async ({ plugin }) => {
  const machine = await plugin.open({ from: 'ready', network: 'off' });
  expect((await plugin.run(machine, 'curl -sS -m 5 https://github.com/')).code).not.toBe(0);
});

test('goes on from what was kept, and changes nothing of it', async ({ plugin }) => {
  const [one, two] = [await plugin.open({ from: 'ready' }), await plugin.open({ from: 'ready', memory: 1024 })];
  await plugin.run(one, 'echo changed > /root/file; touch /root/mine');
  expect((await plugin.run(two, 'cat /root/file; ls /root/mine')).out).toBe('kept\n');
  await plugin.close(one);
  const three = await plugin.open({ from: 'ready' });
  expect((await plugin.run(three, 'cat /root/file; ls /root/mine')).out).toBe('kept\n');
});

test('stays within its limits, and works on after each', async ({ plugin }) => {
  const machine = await plugin.open({ from: 'ready', memory: 512, disk: 256, processes: 200, 'may-leave': 1 });
  expect(Number((await plugin.run(machine, "awk '/MemTotal/ { print $2 }' /proc/meminfo")).out)).toBeLessThan(512 * 1024);
  expect((await plugin.run(machine, 'head -c 400M /dev/zero > /root/big')).said).toContain('No space left');
  await plugin.run(machine, 'rm /root/big');
  expect((await plugin.run(machine, 'tail /dev/zero')).code).not.toBe(0);
  expect((await plugin.run(machine, 'for i in $(seq 400); do sleep 3 & done; wait')).said.toLowerCase()).toContain('fork');
  // Until the last of them is over.
  await new Promise((resolve) => setTimeout(resolve, 4000));
  const sent = await plugin.run(machine, 'head -c 3M /dev/zero | curl -sS -m 20 -o /dev/null --data-binary @- https://github.com/');
  expect(sent.said).toContain('may-leave');
  expect(sent.code).not.toBe(0);
  expect((await plugin.run(machine, 'echo still here')).out).toBe('still here\n');
});

test('ends when its time is over', async ({ plugin }) => {
  const machine = await plugin.open({ from: 'ready', minutes: 1 });
  const { code, lost } = await plugin.run(machine, 'sleep 600');
  expect(lost).toContain('`minutes: 1`');
  expect(code).toBeUndefined();
});

test('refuses limits that it cannot hold', async ({ plugin }) => {
  for (const [options, reason] of [[{ memory: 1 }, '256'], [{ cpus: 2 }, 'no option'], [{ from: 'nothing' }, 'no kept sandbox']] as const) {
    const refused = plugin.open(options).then((machine) => plugin.run(machine, 'true'));
    await expect(refused).rejects.toThrow(reason);
  }
});

test('is gone when the plugin is killed', async ({ plugin, machines }) => {
  await plugin.run(await plugin.open({ from: 'ready' }), 'true');
  expect(machines.left()).not.toEqual([]);
  plugin.process.kill('SIGKILL');
  await new Promise((resolve) => plugin.process.once('exit', resolve));
  await expect.poll(() => machines.left().filter((left) => left.includes('firecracker'))).toEqual([]);
  // The folder of the killed one goes with the next start.
  const next = new Plugin(machines.cache);
  await next.run(await next.open({ from: 'ready' }), 'true');
  await next.end();
});

test('ends with its run while it waits for another one to make the disk', async () => {
  const cache = mkdtempSync('/tmp/everytest-waits-');
  const folder = `${cache}/everytest/machines`;
  mkdirSync(folder, { recursive: true });
  const other = spawn('sh', ['-c', 'exec 9>"$0/lock"; flock 9; echo held; exec sleep 60', folder]);
  await new Promise((resolve) => other.stdout.once('data', resolve));
  const plugin = new Plugin(cache);
  const session = await plugin.open();
  let hasStarted = false;
  plugin.run(session, 'true').then(() => (hasStarted = true), () => {});
  await new Promise((resolve) => setTimeout(resolve, 2000));
  expect(hasStarted || existsSync(`${folder}/from`)).toBe(false);
  const began = Date.now();
  await plugin.end();
  expect(Date.now() - began).toBeLessThan(10_000);
  other.kill('SIGKILL');
  rmSync(cache, { recursive: true, force: true });
});
