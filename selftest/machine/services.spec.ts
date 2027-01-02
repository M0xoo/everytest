// Services beside a machine or a container: what runs in there reaches their ports, and nothing else of this computer.
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { type AddressInfo, connect } from 'node:net';
import { everytest } from '../project';
import { expect, test } from './computer';

const PASSWORD = 'marked-word-0815';
const STORE = `import { createServer } from 'node:http'; import { appendFileSync } from 'node:fs'; import { createInterface } from 'node:readline';
const say = (message) => process.stdout.write(JSON.stringify(message) + '\\n');
let seen;
const store = createServer((request, response) => {
  if (request.url === '/waits') appendFileSync(seen, 'asked at ' + store.address().port + '\\n');
  request.headers.authorization === '${PASSWORD}' ? request.pipe(response) : response.writeHead(401).end();
});
const office = createServer((_, response) => response.end('the office'));
const methods = {
  hello: () => ({ name: 'store', version: '1.0.0', protocol: 1, kinds: [], options: [{ name: 'seen', description: 'A file' }], actions: ['address', 'office'].map((name) => ({ name, description: name, kind: 'read' })) }),
  open: async ({ params }) => { seen = params.options.seen; for (const server of [store, office]) await new Promise((done) => server.listen(0, '127.0.0.1', done)); appendFileSync(seen, 'open\\n'); return 1; },
  call: ({ action }) => action === 'office' ? 'http://127.0.0.1:' + office.address().port : 'store://keeper:${PASSWORD}@127.0.0.1:' + store.address().port,
};
for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  say({ id: request.id, result: (await methods[request.method]?.(request)) ?? null });
}
if (seen) appendFileSync(seen, 'closed\\n');
process.exit();
`;

const SPEC = `import { test, expect } from 'everytest';
import { readFileSync } from 'node:fs';
import { connect } from 'node:net';
const { STORE, WORD, CACHE, CACHE_WORD, DECOY } = process.env;
test('reaches the services alone', async () => {
  const sent = 'chair'.repeat(1_000_000);
  const all = await Promise.all([1, 2, 3].map((one) => fetch(STORE, { method: 'POST', body: one + sent, headers: { authorization: WORD } }).then((answer) => answer.text())));
  expect(all.map((text) => text === text[0] + sent && text[0])).toEqual(['1', '2', '3']);
  expect(await (await fetch(process.env.OFFICE)).text()).toBe('the office');
  console.log('the word is', WORD);

  const cache = connect(Number(CACHE), '127.0.0.1').setNoDelay();
  const answer = () => new Promise((resolve, reject) => cache.once('data', (data) => resolve(String(data))).once('error', reject));
  cache.write('AUTH ' + CACHE_WORD + '\\r\\n');
  expect(await answer()).toBe('+OK\\r\\n');
  const times = [];
  for (let count = 0; count < 200; count++) {
    const began = performance.now();
    cache.write('PING\\r\\n');
    expect(await answer()).toBe('+PONG\\r\\n');
    times.push(performance.now() - began);
  }
  // Whether a program in here has a connection to the port of redis itself, 6379.
  console.log('straight:', readFileSync('/proc/net/tcp', 'utf8').includes(':18EB '));
  cache.destroy();
  console.log('a question to redis:', times.sort((a, b) => a - b)[100].toFixed(2), 'ms');
  await expect(fetch(DECOY)).rejects.toThrow();
});
`;

const NODE = `
    - run: apt-get -qq update && apt-get -qq install -y curl ca-certificates > /dev/null 2>&1
      when: [everytest.config.ts]
    - run: >-
        curl -fsSLO https://nodejs.org/dist/v22.24.0/node-v22.24.0-linux-x64.tar.gz &&
        echo "041b90ba23e6cdf953295aa9eb437e4eba1e161eb492d52b63c1860ae428a463  node-v22.24.0-linux-x64.tar.gz" | sha256sum -c - &&
        tar xzf node-v22.24.0-linux-x64.tar.gz -C /usr/local --strip-components=1
      when: [everytest.config.ts]`;

const PLACES = {
  folder: { machine: '', setup: '', isOpen: true },
  container: { machine: 'machine: { plugin: container, image: "node:24-trixie-slim", network: off }', setup: '', isOpen: false },
  'container with a network': { machine: 'machine: { plugin: container, image: "node:24-trixie-slim" }', setup: '', isOpen: false },
  machine: { machine: 'machine: vm', setup: NODE, isOpen: false },
};

const docker = (...given: string[]) => execFileSync('docker', given, { encoding: 'utf8' }).split('\n').filter(Boolean);
/** Podman gives the containers of a user no network that they share. Under the name of Docker it says so only here. */
const isShared = () => !docker('info').join().includes('buildahVersion');
const left = () => docker('ps', '-a', '--filter', 'name=everytest-', '--format', '{{.Names}}');
const answers = (host: string, port: number) =>
  new Promise<boolean>((resolve) => {
    const socket = connect({ host, port, timeout: 3000 });
    const say = (open: boolean) => {
      socket.destroy();
      resolve(open);
    };
    socket.on('connect', () => say(true));
    socket.on('error', () => say(false));
    socket.on('timeout', () => say(false));
  });

for (const [name, { machine, setup, isOpen }] of Object.entries(PLACES)) {
  test(`a ${name} reaches its services alone`, async ({ project, machines }) => {
    const decoy = createServer((_, response) => response.end('decoy')).listen(0, '127.0.0.1');
    await new Promise((resolve) => decoy.once('listening', resolve));
    const { port } = decoy.address() as AddressInfo;
    const checksums = [createHash('sha256').update(STORE).digest('hex')];
    project.write({
      'config/everytest/agreed.json': JSON.stringify({ checksums }),
      'store.mjs': STORE,
      'everytest.config.ts': '',
      'a.spec.ts': SPEC,
      'everytest.yml': `sandbox:
  ${machine}
  services:
    store: { plugin: ./store.mjs, seen: ${project.at('seen')} }
    cache: { redis: 8 }
  setup:${setup}
    - run: echo {store.port} > port.txt
      when: always
  env: { STORE: "http://{store.host}:{store.port}/", OFFICE: "{store.office}", WORD: "{store.password}", CACHE: "{cache.port}", CACHE_WORD: "{cache.password}", DECOY: "http://127.0.0.1:${port}/" }
`,
    });
    Object.assign(project.env, { XDG_CACHE_HOME: machines.cache, XDG_CONFIG_HOME: project.at('config') });
    // The second goes on from what was kept, with services of its own.
    for (const run of [1, 2]) {
      const { said, exitCode } = await project.run([everytest, 'check']);
      console.log(said);
      expect(said).toContain('the word is •••');
      expect(said).not.toContain(PASSWORD);
      // Said after all questions, so only the decoy can fail the test.
      expect(said).toContain('a question to redis:');
      if (!isOpen) expect(said).toContain(`straight: ${name === 'container with a network' && isShared()}`);
      expect(said).toContain(isOpen ? '1 failed' : '1 passed');
      expect(exitCode).toBe(isOpen ? 1 : 0);
      expect(project.read('seen')).toBe('open\nclosed\n'.repeat(run));
      expect(left()).toEqual([]);
    }
    await project.run([everytest, 'stop', '--all']);
    decoy.close();
  });
}

for (const signal of ['SIGINT', 'SIGKILL'] as const) {
  test(`a port is open inside of its container alone, and nowhere after ${signal}`, async ({ project }) => {
    const checksums = [createHash('sha256').update(STORE).digest('hex')];
    project.write({
      'config/everytest/agreed.json': JSON.stringify({ checksums }),
      'store.mjs': STORE,
      'a.spec.ts': `import { test } from 'everytest';
import { writeFileSync } from 'node:fs';
test('waits', async () => { writeFileSync('/tmp/port', process.env.PORT); await new Promise((resolve) => setTimeout(resolve, 60_000)); });`,
      'everytest.yml': `sandbox:
  machine: { plugin: container, image: "node:24-trixie-slim" }
  services:
    store: { plugin: ./store.mjs, seen: ${project.at('seen')} }
  env: { PORT: "{store.port}" }
`,
    });
    const given = { ...process.env, ...project.env, XDG_CONFIG_HOME: project.at('config') };
    const env = Object.fromEntries(Object.entries(given).filter(([, value]) => value != null)) as any;
    const running = spawn(everytest, ['check'], { cwd: project.directory, env, stdio: 'ignore' });
    const ended = new Promise((resolve) => running.on('exit', resolve));
    await expect.poll(() => docker('exec', left()[0], 'sh', '-c', 'cat /tmp/port || true').join(), { timeout: 60_000 }).toMatch(/^\d+$/);
    const [name] = left();
    const port = Number(docker('exec', name, 'cat', '/tmp/port')[0]);
    const inside = docker('exec', name, 'node', '-e', `fetch('http://127.0.0.1:${port}').then((answer) => console.log(answer.status))`);
    expect(inside).toEqual(['401']);
    const [address] = docker('inspect', name, '--format', '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}');
    if (isShared()) {
      expect(address).toMatch(/^\d+\./);
      expect(await answers(address, port)).toBe(false);
    }
    expect(await answers('127.0.0.1', port)).toBe(true);
    running.kill(signal);
    await ended;
    await expect.poll(left, { timeout: 20_000 }).toEqual([]);
    await expect.poll(() => answers('127.0.0.1', port), { timeout: 20_000 }).toBe(false);
    expect(project.read('seen')).toBe('open\nclosed\n');
  });
}

test('nothing of a machine and its services stays after SIGKILL', async ({ project, machines }) => {
  const checksums = [createHash('sha256').update(STORE).digest('hex')];
  project.write({
    'config/everytest/agreed.json': JSON.stringify({ checksums }),
    'store.mjs': STORE,
    'everytest.config.ts': '',
    'a.spec.ts': `import { test } from 'everytest';
test('waits', async ({ request }) => { await request.get(process.env.STORE + '/waits'); await new Promise((resolve) => setTimeout(resolve, 60_000)); });`,
    'everytest.yml': `sandbox:
  machine: vm
  services:
    store: { plugin: ./store.mjs, seen: ${project.at('seen')} }
  setup:${NODE}
  env: { STORE: "http://127.0.0.1:{store.port}" }
`,
  });
  const given = { ...process.env, ...project.env, XDG_CACHE_HOME: machines.cache, XDG_CONFIG_HOME: project.at('config') };
  const env = Object.fromEntries(Object.entries(given).filter(([, value]) => value != null)) as any;
  const running = spawn(everytest, ['check'], { cwd: project.directory, env, stdio: ['ignore', 'inherit', 'inherit'] });
  const ended = new Promise((resolve) => running.on('exit', resolve));
  const seen = () => (project.has('seen') ? project.read('seen') : '');
  await expect.poll(seen, { timeout: 200_000 }).toMatch(/asked at \d+/);
  const port = Number(seen().match(/asked at (\d+)/)![1]);
  expect(await answers('127.0.0.1', port)).toBe(true);
  running.kill('SIGKILL');
  await ended;
  await expect.poll(() => answers('127.0.0.1', port), { timeout: 20_000 }).toBe(false);
  await expect.poll(seen, { timeout: 20_000 }).toBe(`open\nasked at ${port}\nclosed\n`);
});
