// The runs of a team in containers on the computer of its server.
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { join } from 'node:path';
import { createServer } from 'node:tls';
import { expect, test } from 'everytest';
import { setUp } from '../own-server';
import { freePort } from '../project';

const everytest = process.env.EVERYTEST_UNDER_TEST!;
const IMAGE = 'everytest-machine-tried';
test.skip(!process.env.SELFTEST_SERVER_IMAGE, 'needs Docker, where SELFTEST_SERVER_IMAGE names an image');

const docker = (...words: string[]) => execFileSync('docker', words, { encoding: 'utf8' }).trim();

/** The image of the machines, which trusts the certificate of this test, and where the server is for them. */
function made(folder: string) {
  mkdirSync(folder, { recursive: true });
  const host = docker('network', 'inspect', 'bridge', '--format', '{{(index .IPAM.Config 0).Gateway}}');
  const [key, certificate] = ['key.pem', 'ca.crt'].map(name => join(folder, name));
  // Without the config it would be the certificate of an authority, which no server may show as its own.
  writeFileSync(join(folder, 'openssl.cnf'), `[req]\nprompt=no\ndistinguished_name=name\nx509_extensions=more\n[name]\nCN=server\n[more]\nbasicConstraints=CA:FALSE\nsubjectAltName=IP:${host}\n`);
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-keyout', key, '-out', certificate, '-config', join(folder, 'openssl.cnf')], { stdio: 'pipe' });
  writeFileSync(join(folder, 'Dockerfile'), 'FROM node:24\nCOPY ca.crt /ca.crt\nENV SSL_CERT_FILE=/ca.crt\n');
  docker('build', '--quiet', '--tag', IMAGE, folder);
  return { host, key, certificate };
}

test('containers do all that a server needs', async ({ terminal }, info) => {
  made(info.outputPath('image'));
  const { stdout, stderr, exitCode } = await terminal.exec([everytest, 'plugin', 'check', 'containers', `image=${IMAGE}`]);
  expect(stdout + stderr).not.toContain('✗');
  expect(exitCode, stdout + stderr).toBe(0);
  expect(docker('ps', '--all', '--quiet', '--filter', 'label=everytest.owner')).toBe('');
});

test('two runs at once share nothing, and what they leave is gone', async ({ terminal }, info) => {
  const { host, key, certificate } = made(info.outputPath('image'));
  const [port, open] = [await freePort(), await freePort()];
  const address = `https://${host}:${open}`;
  const env = { PATH: process.env.PATH!, HOME: info.outputPath('home'), SSL_CERT_FILE: certificate };
  mkdirSync(env.HOME);
  const yaml = `machines: { plugin: containers, image: ${IMAGE}, processors: 1, memory: 2 }\nlimits: { machines: 2 }\n`;
  const server = await setUp(terminal, { everytest, folder: info.outputPath('server'), address, listen: `127.0.0.1:${port}`, yaml, env });
  const proxy = createServer({ key: readFileSync(key), cert: readFileSync(certificate) }, way => {
    const on = connect(port, '127.0.0.1');
    way.on('error', () => on.destroy());
    on.on('error', () => way.destroy());
    way.pipe(on).pipe(way);
  });
  await new Promise<void>(ready => proxy.listen(open, host, ready));
  try {
    const run = async (name: string) => {
      const project = info.outputPath(name);
      mkdirSync(project);
      writeFileSync(join(project, 'shop.spec.ts'), `import { expect, test } from 'everytest';
import { existsSync, writeFileSync } from 'node:fs';
import { createServer, get } from 'node:http';
import { networkInterfaces } from 'node:os';
test('is alone', async () => {
  test.setTimeout(90_000);
  expect(existsSync('/kept')).toBe(false);
  writeFileSync('/kept', '');
  expect(existsSync('/var/run/docker.sock')).toBe(false);
  const own = networkInterfaces().eth0![0].address;
  createServer((_, answer) => answer.end('${name}')).listen(8080, '0.0.0.0');
  const others = own.replace(/\\d+$/, '');
  // Long enough that both are there at the same time.
  const seen = new Set();
  for (const end = Date.now() + 40_000; Date.now() < end; ) {
    await Promise.all([2, 3, 4, 5].map(last => new Promise<void>(done => {
      const asked = get({ host: others + last, port: 8080, timeout: 1000 }, answer => answer.on('data', data => seen.add(String(data))).on('end', done));
      asked.on('error', () => done());
      asked.on('timeout', () => asked.destroy());
    })));
    await new Promise(next => setTimeout(next, 1000));
  }
  expect([...seen]).toEqual(['${name}']);
});
`);
      // The folder of results is one that git ignores, and what git ignores is not sent.
      await terminal.exec(['git', 'init', '-q'], { cwd: project });
      const { stdout, stderr, exitCode } = await terminal.exec([everytest, 'check', '--on', 'everytest'], { cwd: project, env: { ...env, EVERYTEST_SERVER: address, EVERYTEST_KEY: server.key } });
      return { said: stdout + stderr, exitCode };
    };
    const both = Promise.all([run('one'), run('two')]);
    // So that the test above cannot pass because they came one after the other.
    await expect.poll(() => docker('ps', '--quiet', '--filter', 'label=everytest.owner').split('\n').length, { timeout: 60_000 }).toBe(2);
    for (const { said, exitCode } of await both) expect(exitCode, said).toBe(0);
    await expect.poll(async () => (await server.ask('GET', '/accounts/acme/runs')).body.runs).toMatchObject([{ state: 'passed' }, { state: 'passed' }]);
    await expect.poll(() => docker('ps', '--all', '--quiet', '--filter', 'label=everytest.owner'), { timeout: 60_000 }).toBe('');
  } finally {
    proxy.close();
    await server.end();
  }
});
