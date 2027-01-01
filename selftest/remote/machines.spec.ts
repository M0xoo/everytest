// The computers of a team as the machines of its server, over SSH: one run at a time has each, and leaves nothing behind.
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { dirname, join } from 'node:path';
import { expect, test as base } from 'everytest';
import { setUp } from '../own-server';
import { freePort } from '../project';

const everytest = process.env.EVERYTEST_UNDER_TEST!;

interface Rack {
  /** What a command sees, with an `ssh` that knows the computers `one` and `two`. */
  env: Record<string, string>;
  /** The home directory of a computer. */
  home(name: string): string;
  /** Speaks with a plugin that was just started, as a server does. */
  begin(hosts?: string[]): Server;
}

interface Server {
  call(action: string, params?: unknown): Promise<any>;
  /** Runs a command on a machine, and answers what it said and its code. */
  on(machine: string, command: string): Promise<{ said: string; code?: number }>;
}

const test = base.extend<{ rack: Rack }>({
  rack: async ({ terminal }, use) => {
    const all = realpathSync(mkdtempSync('/tmp/er-'));
    const sh = async (command: string) => {
      const { stdout, stderr, exitCode } = await terminal.exec(['/bin/sh', '-c', command]);
      expect(exitCode, `${command}\n${stdout}${stderr}`).toBe(0);
    };
    const names = ['one', 'two'];
    for (const name of names) await sh(`"${__dirname}/machine.sh" start "${join(all, name)}"`);
    const config = names.map(name => readFileSync(join(all, name, 'ssh_config'), 'utf8').split('Host stranger')[0].replace('Host box', `Host ${name}`)
      + `  IdentitiesOnly yes\n  UserKnownHostsFile ${join(all, name, 'known')}\n`);
    writeFileSync(join(all, 'ssh_config'), config.join('') + config[0].replace('Host one', 'Host unknown').replace(join(all, 'one', 'known'), '/dev/null') + 'Host nobody\n  HostName 127.0.0.1\n  Port 1\n');
    mkdirSync(join(all, 'bin'));
    writeFileSync(join(all, 'bin/ssh'), `#!/bin/sh\nexec /usr/bin/ssh -F "${all}/ssh_config" "$@"\n`, { mode: 0o755 });
    const env = { PATH: `${all}/bin:${process.env.PATH}`, HOME: all };
    const plugins: ReturnType<typeof spawn>[] = [];
    await use({
      env,
      home: name => join(all, name, 'my home'),
      begin(hosts = names) {
        const plugin = spawn(join(dirname(everytest), 'everytest-ssh'), { env, stdio: ['pipe', 'pipe', 'inherit'] });
        plugins.push(plugin);
        const waiting = new Map<number, { resolve(result: unknown): void; reject(error: Error): void }>();
        const told: any[] = [];
        createInterface({ input: plugin.stdout! }).on('line', line => {
          const message = JSON.parse(line);
          if (message.id === undefined) return void told.push(message);
          const { resolve, reject } = waiting.get(message.id)!;
          message.error ? reject(new Error(`${message.error.code}: ${message.error.message}`)) : resolve(message.result);
        });
        let last = 0;
        const ask = (method: string, more: object) => new Promise<any>((resolve, reject) => {
          const id = ++last;
          waiting.set(id, { resolve, reject });
          plugin.stdin!.write(`${JSON.stringify({ id, method, ...more })}\n`);
        });
        const open = (options: object) => ask('open', { params: { directory: all, options: { hosts, ...options } } });
        const place = ask('hello', { params: { protocol: 1 } }).then(() => open({}));
        return {
          call: async (action, params) => ask('call', { session: await place, action, params }),
          async on(machine, command) {
            await place;
            const session = await open({ machine });
            await ask('call', { session, action: 'start', params: { command } });
            const its = () => told.filter(message => message.session === session);
            await expect.poll(() => its().some(message => message.event === 'ended')).toBe(true);
            const said = its().map(({ event, data }) => (event === 'data' ? Buffer.from(data.data, 'base64').toString() : event === 'said' ? data.text : ''));
            return { said: said.join('').trim(), code: its().find(message => message.event === 'ended').data.code };
          },
        };
      },
    });
    for (const plugin of plugins) plugin.kill();
    for (const name of names) {
      // The one that watches ends once there is no claim.
      rmSync(join(all, name, 'my home/.everytest-machine'), { force: true });
      await sh(`"${__dirname}/machine.sh" stop "${join(all, name)}"`);
    }
    rmSync(all, { recursive: true, force: true });
  },
});

const run = (name: string, more: object = {}) => ({ owner: 'server', name, seconds: 600, wants: {}, ...more });

test('does all that a server needs', async ({ rack, terminal }) => {
  test.setTimeout(240_000);
  const { stdout, stderr, exitCode } = await terminal.exec([everytest, 'plugin', 'check', 'ssh', 'hosts=one,two'], { env: rack.env });
  expect(stdout + stderr).not.toContain('✗');
  expect(exitCode, stdout + stderr).toBe(0);
});

test('a server whose name begins with a dash gets a computer too', async ({ rack }) => {
  const server = rack.begin(['one']);
  expect(await server.call('start', run('a', { owner: '-server' }))).toEqual({ is_on: true });
  expect(await server.call('list', { owner: '-server' })).toEqual(['a']);
  await server.call('stop', { owner: '-server', name: 'a' });
  expect(await server.call('list', { owner: '-server' })).toEqual([]);
});

test('a run finds nothing of the one before, and nothing of it goes on', async ({ rack }) => {
  const server = rack.begin(['one']);
  expect(await server.call('start', run('first'))).toEqual({ is_on: true });
  const left = `${rack.home('one')}/still`;
  const begun = await server.on('first', `echo secret > ~/kept; mkdir ~/closed; touch ~/closed/x; chmod -w ~/closed
    trap '' HUP; perl -e 'while (1) { open F, ">>", "${left}"; print F "."; close F; select undef, undef, undef, 0.05 }' >/dev/null 2>&1 & echo "$HOME"`);
  expect(begun).toEqual({ said: `${rack.home('one')}/everytest-run`, code: 0 });
  await expect.poll(() => existsSync(left)).toBe(true);
  await server.call('stop', { owner: 'server', name: 'first' });

  const size = () => readFileSync(left, 'utf8').length;
  const before = size();
  await new Promise(resolve => setTimeout(resolve, 500));
  expect(size()).toBe(before);
  expect(readdirSync(rack.home('one')).filter(name => name.includes('everytest'))).toEqual(['.everytest-machine.sh']);
  expect(await server.call('start', run('second'))).toEqual({ is_on: true });
  expect((await server.on('second', 'ls ~')).said).toBe('tmp');
});

test('a run that nobody stops ends when its time is over', async ({ rack }) => {
  const server = rack.begin(['one']);
  expect(await server.call('start', run('first', { seconds: 8 }))).toEqual({ is_on: true });
  await server.on('first', "trap '' HUP; sleep 600 >/dev/null 2>&1 &");
  const left = () => readdirSync(rack.home('one')).filter(name => name.includes('everytest'));
  expect(left()).toContain('everytest-run');
  // Nobody asks the computer for anything in the meantime.
  await expect.poll(left).toEqual(['.everytest-machine.sh']);
});

test('a computer is only there for the run that has it', async ({ rack }) => {
  const server = rack.begin(['one']);
  expect(await server.call('start', run('first'))).toEqual({ is_on: true });
  // Also for a server that was started again, and for another one.
  const other = rack.begin(['one']);
  expect(await other.call('start', run('first'))).toEqual({ is_on: true });
  expect(await other.call('start', run('second'))).toEqual({ is_on: false, why: 'other runs have one' });
  expect(await other.call('start', run('first', { owner: 'stranger' }))).toMatchObject({ is_on: false });
  await other.call('stop', { owner: 'stranger', name: 'first' });
  expect(await server.call('list', { owner: 'server' })).toEqual(['first']);
  expect(await server.call('list', { owner: 'stranger' })).toEqual([]);

  await other.call('stop', { owner: 'server', name: 'first' });
  expect(await other.call('start', run('second'))).toEqual({ is_on: true });
  // This one still believes that the first has it.
  const late = await server.on('first', 'echo ran');
  expect(late.said).not.toContain('ran');
  expect(late.code).not.toBe(0);
});

test('runs that come at once get computers of their own', async ({ rack }) => {
  const server = rack.begin();
  const names = ['a', 'b', 'c'];
  const started = await Promise.all(names.map(name => server.call('start', run(name))));
  const on = names.filter((_, index) => started[index].is_on);
  // Two that want the same computer at one moment may both have to ask again.
  for (const name of names) if (!on.includes(name) && (await server.call('start', run(name))).is_on) on.push(name);
  expect(on).toHaveLength(2);
  expect((await server.call('list', { owner: 'server' })).sort()).toEqual(on.sort());
  const homes = await Promise.all(on.map(async name => (await server.on(name, 'echo ~')).said));
  expect(homes.sort()).toEqual(['one', 'two'].map(name => `${rack.home(name)}/everytest-run`));
});

test('says what cannot be, and goes on without a computer that is off', async ({ rack }) => {
  const server = rack.begin(['nobody', 'one']);
  await expect(server.call('start', run('a', { wants: { system: 'windows' } }))).rejects.toThrow('nobody');
  await expect(rack.begin(['one']).call('start', run('a', { wants: { system: 'windows' } }))).rejects.toThrow('invalid: ');
  await expect(server.call('start', run('a; touch x'))).rejects.toThrow('invalid: ');
  // The keys are those of the server's user, and somebody else may read this.
  await expect(rack.begin(['unknown']).call('start', run('a'))).rejects.toThrow(/Run `ssh unknown` once .* the user of the server: put `sudo -u \S+` in front/);
  const { memory, problems } = await server.call('offer');
  expect(memory).toBeGreaterThan(1);
  expect(problems).toEqual([expect.stringContaining('nobody')]);
  expect(await server.call('start', run('a', { wants: { memory: 1 } }))).toEqual({ is_on: true });
  expect(await server.call('start', run('b'))).toEqual({ is_on: false, why: expect.stringMatching(/^other runs have one; nobody: /) });
  // It is over there too once it is off.
  await server.call('stop', { owner: 'server', name: 'a' });
});

test('check names a computer that is off', async ({ rack, terminal }, info) => {
  const folder = info.outputPath('server');
  mkdirSync(folder);
  const file = join(folder, 'server.yml');
  writeFileSync(file, `listen: 127.0.0.1:${await freePort()}\nstorage: { plugin: storage, file: everytest.db }\nmachines: { plugin: ssh, hosts: [nobody, one] }\n`);
  const check = () => terminal.exec([everytest, 'server', 'check'], { cwd: folder, env: rack.env });
  const { stdout } = await check();
  expect(stdout).toMatch(/✗ machines: nobody: /);
  writeFileSync(file, readFileSync(file, 'utf8').replace('nobody, ', ''));
  expect((await check()).stdout).toMatch(/✗ machines: .* do not reach the server at http:\/\/127\.0\.0\.1:\d+\/, .*Set `address` in server\.yml/);
});

test('a run of a team goes to one of its computers, through a server of its own', async ({ rack, terminal }, info) => {
  const address = `http://localhost:${await freePort()}`;
  const folder = info.outputPath('server');
  const yaml = 'machines: { plugin: ssh, hosts: [one, two] }\nlimits: { machines: 2 }\n';
  const server = await setUp(terminal, { everytest, folder, address, listen: new URL(address).host.replace('localhost', '127.0.0.1'), yaml, env: rack.env });
  try {
    const project = info.outputPath('shop');
    mkdirSync(project);
    writeFileSync(join(project, 'shop.spec.ts'), `import { expect, test } from 'everytest';
import { homedir } from 'node:os';
test('is there', () => console.log('at ' + homedir()));
test('adds up', () => expect(1 + 1).toBe(3));
`);
    // The folder of results is one that git ignores, and what git ignores is not sent.
    await terminal.exec(['git', 'init', '-q'], { cwd: project });
    const env = { ...rack.env, HOME: info.outputPath('home'), EVERYTEST_SERVER: address, EVERYTEST_KEY: server.key };
    mkdirSync(env.HOME);
    // Somebody else has both of them at first.
    const other = rack.begin();
    for (const name of ['a', 'b']) expect(await other.call('start', run(name))).toEqual({ is_on: true });
    const checked = terminal.exec([everytest, 'check', '--on', 'everytest'], { cwd: project, env });
    await expect.poll(async () => (await server.ask('GET', '/accounts/acme/runs')).body.runs).toMatchObject([{ state: 'running' }]);
    // A run says what it waits for after 3 quiet seconds.
    await new Promise(resolve => setTimeout(resolve, 8000));
    for (const name of ['a', 'b']) await other.call('stop', { owner: 'server', name });
    const { stdout, stderr, exitCode } = await checked;
    expect(stdout + stderr).toContain('other runs have one and two');
    expect(stdout, stderr).toMatch(/at \S+\/(one|two)\/my home\/everytest-run/);
    expect(stdout).toContain('1 failed');
    expect(exitCode).toBe(1);
    await expect.poll(async () => (await server.ask('GET', '/accounts/acme/runs')).body.runs).toMatchObject([{ state: 'failed', tests: 2, failed: 1 }]);
    // The computers are as they were.
    await expect.poll(() => ['one', 'two'].filter(name => existsSync(join(rack.home(name), 'everytest-run')))).toEqual([]);
  } finally {
    await server.end();
  }
});
