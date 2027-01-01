// A machine with another system gets its EveryTest from the release of the same version. The machine here is this computer,
// which only says that it is another one, and the release is on a server of the test.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer, get } from 'node:http';
import { createServer as createSafeServer } from 'node:https';
import { connect } from 'node:net';
import { dirname, join } from 'node:path';
import { expect, test as base, type Office } from './office';

const SYSTEM = 'linux-riscv64';
const ARCHIVE = `everytest-${SYSTEM}.tar.gz`;
const AFAR = ['check', '--on', 'office'];

interface Release {
  /** Where the programs are kept. */
  kept: string;
  /** What was asked for so far. */
  asked: string[];
  run(env: Record<string, string>): ReturnType<Office['run']>;
  /** Lets the machine forget its EveryTest. */
  forget(): Promise<string>;
  address: string;
  /** The same release in a folder. */
  folder: string;
  version: string;
}

const test = base.extend<{ release: Release }>({
  release: async ({ office }, use) => {
    const version = (await office.run(['--version'])).stdout.trim().split(' ')[1];
    const folder = join(office.folder, 'releases');
    const files = join(folder, 'download', `v${version}`);
    const programs = join(office.folder, `everytest-${SYSTEM}`);
    for (const path of [files, programs, join(office.folder, 'system')]) mkdirSync(path, { recursive: true });
    // A release has the plugins too; one will do.
    for (const name of ['everytest', 'everytest-ssh']) cpSync(join(dirname(office.everytest), name), join(programs, name));
    await office.here(`tar -czf '${files}/${ARCHIVE}' -C '${office.folder}' everytest-${SYSTEM}`);
    const archive = readFileSync(join(files, ARCHIVE));
    const sum = createHash('sha256').update(archive).digest('hex');
    writeFileSync(join(files, 'SHA256SUMS'), `${sum}  ${ARCHIVE}\n`);

    const asked: string[] = [];
    const server = createServer((request, response) => {
      asked.push(`${request.method} ${request.url}`);
      const [, kind, ...path] = request.url!.split('/');
      const file = join(folder, ...path);
      if (kind === 'none' || !existsSync(file)) return response.writeHead(404).end();
      const content = file.endsWith('SUMS') && kind === 'wrong' ? Buffer.from(`${'0'.repeat(64)}  ${ARCHIVE}\n`) : readFileSync(file);
      response.writeHead(200, { 'content-length': content.length });
      if (request.method === 'HEAD') return response.end();
      if (kind !== 'cut' || file.endsWith('SUMS')) return response.end(content);
      response.write(content.subarray(0, content.length / 2), () => response.destroy());
    });
    await new Promise<void>(done => server.listen(0, '127.0.0.1', done));

    const home = join(office.folder, 'machine/my home');
    writeFileSync(join(office.folder, 'system/uname'), '#!/bin/sh\n[ "$1" = -s ] && echo Linux || echo riscv64\n', { mode: 0o755 });
    const way = join(office.folder, 'way');
    writeFileSync(way, `#!/bin/sh\nexport HOME='${home}' XDG_CACHE_HOME='${home}/.cache' PATH='${office.folder}/system':"$PATH"\nexec sh -c "$1"\n`, { mode: 0o755 });
    office.write({
      'machines.yml': `office:\n  connection: { command: "${way}" }\n`,
      'everytest.lock': JSON.stringify({ programs: { [way]: { sha256: createHash('sha256').update(way).digest('hex') } } }),
    });
    await use({
      kept: join(office.env.XDG_CACHE_HOME, 'everytest/programs', version),
      asked,
      run: env => office.run(AFAR, { CI: '1', ...env }),
      forget: () => office.here(`rm -r '${home}/.cache/everytest/builds'`),
      address: `http://127.0.0.1:${(server.address() as { port: number }).port}`,
      folder,
      version,
    });
    server.closeAllConnections();
    server.close();
  },
});

test('programs that are missing are fetched once', async ({ release }) => {
  const env = { EVERYTEST_DOWNLOADS: `${release.address}/good` };
  const first = await release.run(env);
  expect(first.stderr).toMatch(new RegExp(`Downloading everytest-${SYSTEM} \\(\\d+\\.\\d MB\\) from ${env.EVERYTEST_DOWNLOADS}/download/v${release.version} to ${release.kept}/${SYSTEM}\n`));
  expect(first.stdout).toContain('1 passed');
  expect(readdirSync(release.kept)).toEqual([SYSTEM]);
  await release.forget();
  const count = release.asked.length;
  const second = await release.run(env);
  expect(second.stdout).toContain('1 passed');
  expect(second.stderr).toContain('Setting up EveryTest');
  expect(second.stderr).not.toContain('Downloading');
  expect(release.asked).toHaveLength(count);
});

test('they come through the proxy of a company, with a certificate of its own', async ({ release, office }) => {
  const [key, cert] = ['key.pem', 'cert.pem'].map(name => join(office.folder, name));
  const names = ['-subj', '/CN=releases.test', '-addext', 'subjectAltName=DNS:releases.test'];
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', ...names, '-keyout', key, '-out', cert], { stdio: 'pipe' });
  const safe = createSafeServer({ key: readFileSync(key), cert: readFileSync(cert) }, (request, response) => {
    get(`${release.address}${request.url}`, { method: request.method }, answer => {
      response.writeHead(answer.statusCode!, answer.headers);
      answer.pipe(response);
    });
  });
  const ways: string[] = [];
  const proxy = createServer().on('connect', (request, way) => {
    ways.push(request.url!);
    const on = connect((safe.address() as { port: number }).port, '127.0.0.1', () => way.write('HTTP/1.1 200 OK\r\n\r\n'));
    on.pipe(way).pipe(on);
    for (const end of [on, way]) end.on('error', () => {});
  });
  for (const server of [safe, proxy]) await new Promise<void>(done => server.listen(0, '127.0.0.1', done));
  const env = {
    EVERYTEST_DOWNLOADS: 'https://releases.test/good',
    HTTPS_PROXY: `http://127.0.0.1:${(proxy.address() as { port: number }).port}`,
    NO_PROXY: '',
  };
  try {
    const stranger = await release.run(env);
    expect(stranger.stderr).toMatch(/cannot download https:\/\/releases\.test\/.*/);
    expect(existsSync(release.kept) ? readdirSync(release.kept) : []).toEqual([]);
    const { stdout, stderr } = await release.run({ ...env, CURL_CA_BUNDLE: cert });
    expect(stdout, stderr).toContain('1 passed');
    expect(new Set(ways)).toEqual(new Set(['releases.test:443']));
  } finally {
    for (const server of [safe, proxy]) {
      server.closeAllConnections();
      server.close();
    }
  }
});

test('two runs can fetch them at once', async ({ release }) => {
  const env = { EVERYTEST_DOWNLOADS: `${release.address}/good` };
  const both = await Promise.all([release.run(env), release.run(env)]);
  const said = both.map(({ stdout, stderr, exitCode }) => `ended with ${exitCode}\n${stdout}${stderr}`).join('\n');
  for (const { stdout } of both) expect(stdout, said).toContain('1 passed');
  expect(readdirSync(release.kept)).toEqual([SYSTEM]);
});

for (const [kind, problem] of [
  ['wrong', `the download of ${ARCHIVE} is damaged`],
  ['cut', `cannot download .*/${ARCHIVE}`],
  ['none', 'cannot download .*/SHA256SUMS'],
]) {
  test(`nothing runs and nothing stays when the download is: ${kind}`, async ({ release }) => {
    const { stdout, stderr, exitCode } = await release.run({ EVERYTEST_DOWNLOADS: `${release.address}/${kind}` });
    expect(stderr).toMatch(new RegExp(problem));
    expect(stderr).toContain(`put the programs from ${ARCHIVE} of release v${release.version} into ${release.kept}/${SYSTEM}`);
    expect(stdout).not.toContain('passed');
    expect(exitCode).toBe(1);
    expect(readdirSync(release.kept)).toEqual([]);
  });
}

test('they can come from a folder', async ({ release }) => {
  const { stdout, stderr } = await release.run({ EVERYTEST_DOWNLOADS: release.folder });
  expect(stderr).toContain(`from ${release.folder}/download/v${release.version}`);
  expect(stdout).toContain('1 passed');
  expect(release.asked).toEqual([]);
});

test('downloads can be forbidden', async ({ release }) => {
  const { stderr, exitCode } = await release.run({ EVERYTEST_DOWNLOADS: `${release.address}/good`, EVERYTEST_NO_DOWNLOADS: '1' });
  expect(stderr).toContain('EVERYTEST_NO_DOWNLOADS forbids to download it');
  expect(stderr).toContain(`put the programs from ${ARCHIVE} of release v${release.version} into ${release.kept}/${SYSTEM}`);
  expect(exitCode).toBe(1);
  expect(release.asked).toEqual([]);
});

test('a build that was never released has nothing to fetch', async ({ release }) => {
  const { stderr, exitCode } = await release.run({});
  test.skip(stderr.includes('Downloading'), 'this one was');
  expect(stderr).toContain(`Build the same source for ${SYSTEM} and put its programs into`);
  expect(exitCode).toBe(1);
});
