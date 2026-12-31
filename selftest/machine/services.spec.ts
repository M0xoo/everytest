// Services beside a machine or a container: what runs in there reaches their ports, and nothing else of this computer.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { everytest } from '../project';
import { expect, test } from './computer';

const PASSWORD = 'marked-word-0815';
const STORE = `import { createServer } from 'node:http'; import { appendFileSync } from 'node:fs'; import { createInterface } from 'node:readline';
const say = (message) => process.stdout.write(JSON.stringify(message) + '\\n');
const store = createServer((request, response) => request.headers.authorization === '${PASSWORD}' ? request.pipe(response) : response.writeHead(401).end());
let seen;
const methods = {
  hello: () => ({ name: 'store', version: '1.0.0', protocol: 1, kinds: [], options: [{ name: 'seen', description: 'A file' }], actions: [{ name: 'address', description: 'Where it is', kind: 'read' }] }),
  open: async ({ params }) => { seen = params.options.seen; await new Promise((done) => store.listen(0, '127.0.0.1', done)); appendFileSync(seen, 'open\\n'); return 1; },
  call: () => 'store://keeper:${PASSWORD}@127.0.0.1:' + store.address().port,
};
for await (const line of createInterface({ input: process.stdin })) {
  const request = JSON.parse(line);
  say({ id: request.id, result: (await methods[request.method]?.(request)) ?? null });
}
if (seen) appendFileSync(seen, 'closed\\n');
process.exit();
`;

const SPEC = `import { test, expect } from 'everytest';
import { connect } from 'node:net';
const { STORE, WORD, CACHE, DECOY } = process.env;
test('reaches the services alone', async () => {
  const sent = 'chair'.repeat(1_000_000);
  const all = await Promise.all([1, 2, 3].map((one) => fetch(STORE, { method: 'POST', body: one + sent, headers: { authorization: WORD } }).then((answer) => answer.text())));
  expect(all.map((text) => text === text[0] + sent && text[0])).toEqual(['1', '2', '3']);
  console.log('the word is', WORD);
  await expect(fetch(DECOY)).rejects.toThrow();

  const cache = connect(Number(CACHE), '127.0.0.1').setNoDelay();
  const answer = () => new Promise((resolve, reject) => cache.once('data', (data) => resolve(String(data))).once('error', reject));
  const times = [];
  for (let count = 0; count < 200; count++) {
    const began = performance.now();
    cache.write('PING\\r\\n');
    expect(await answer()).toBe('+PONG\\r\\n');
    times.push(performance.now() - began);
  }
  cache.destroy();
  console.log('a question to redis:', times.sort((a, b) => a - b)[100].toFixed(2), 'ms');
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
  machine: { machine: 'machine: vm', setup: NODE, isOpen: false },
};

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
  env: { STORE: "http://{store.host}:{store.port}/", WORD: "{store.password}", CACHE: "{cache.port}", DECOY: "http://127.0.0.1:${port}/" }
`,
    });
    Object.assign(project.env, { XDG_CACHE_HOME: machines.cache, XDG_CONFIG_HOME: project.at('config') });
    // The second goes on from what was kept, with services of its own.
    for (const run of [1, 2]) {
      const { said, exitCode } = await project.run([everytest, 'check']);
      console.log(said);
      expect(said).toContain('the word is •••');
      expect(said).not.toContain(PASSWORD);
      expect(said).toContain(isOpen ? '1 failed' : '1 passed');
      expect(exitCode).toBe(isOpen ? 1 : 0);
      expect(project.read('seen')).toBe('open\nclosed\n'.repeat(run));
      const left = execFileSync('docker', ['ps', '-a', '--filter', 'name=everytest-', '--format', '{{.Names}}'], { encoding: 'utf8' });
      expect(left).toBe('');
    }
    await project.run([everytest, 'stop', '--all']);
    decoy.close();
  });
}
