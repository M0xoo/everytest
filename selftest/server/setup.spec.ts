// From an empty folder to a server that its owner is signed in to, with nothing but the command.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer as createProxy } from 'node:http';
import { createServer } from 'node:net';
import { join } from 'node:path';
import { createServer as createSafeServer } from 'node:tls';
import { freePort } from '../project';
import { ended, everytest, expect, started, test as base } from './team';

interface Own {
  folder: string;
  address: string;
  /** What its commands find in their environment. */
  env: Record<string, string>;
  run(...given: string[]): Promise<{ stdout: string; stderr: string; exitCode: number }>;
  /** Sets the server up and starts it, and answers the link of its owner. */
  begin(name?: string): Promise<string>;
}

const linkIn = (text: string) => text.match(/http\S+\/v1\/owner\/\S+/)![0];

const test = base.extend<{ own: Own }>({
  own: async ({ terminal }, use, info) => {
    const folder = info.outputPath('own');
    mkdirSync(folder, { recursive: true });
    const address = `http://localhost:${await freePort()}`;
    const env: Record<string, string> = { HOME: folder, XDG_CONFIG_HOME: join(folder, '.config'), USER: 'grace', EVERYTEST_SERVER: address };
    const run = (...given: string[]) => terminal.exec([everytest, ...given], { cwd: folder, env });
    const servers: Awaited<ReturnType<typeof started>>[] = [];
    await use({
      folder,
      address,
      env,
      run,
      async begin(name = 'grace') {
        const { stdout, stderr, exitCode } = await run('server', 'setup', '--address', address, '--name', name);
        expect(exitCode, stderr).toBe(0);
        servers.push(await started([everytest, 'server'], folder, {}));
        return linkIn(stdout);
      },
    });
    for (const server of servers) await ended(server.process);
  },
});

// It has a server of its own, so the other shape has nothing to add.
test.skip(({ shape }) => shape === 'calls', 'has a server of its own');

test('the proxy of a company is not asked for a server on this computer', async ({ own }) => {
  const link = await own.begin();
  const asked: string[] = [];
  const proxy = createProxy((request, response) => {
    asked.push(`${request.method} ${request.url}`);
    response.writeHead(502).end();
  });
  await new Promise<void>(done => proxy.listen(0, '127.0.0.1', done));
  const { port } = proxy.address() as { port: number };
  Object.assign(own.env, { HTTP_PROXY: `http://127.0.0.1:${port}`, http_proxy: `http://127.0.0.1:${port}`, NO_PROXY: '', no_proxy: '' });
  const signedIn = await own.run('login', '--link', link);
  const checked = await own.run('server', 'check');
  proxy.close();
  expect(asked).toEqual([]);
  expect(signedIn.exitCode, signedIn.stderr).toBe(0);
  expect(checked.stdout).toContain(own.address);
});

test('two commands make a server, and the command signs its owner in', async ({ own, request }) => {
  const link = await own.begin();
  const { stdout, stderr, exitCode } = await own.run('login', '--link', link);
  expect(exitCode, stderr).toBe(0);
  expect(stdout).toContain(`signed in to ${own.address} as grace`);
  const { token } = JSON.parse(readFileSync(join(own.folder, '.config/everytest/servers.json'), 'utf8'))[own.address];
  const headers = { authorization: `Bearer ${token}` };
  const me = await (await request.get(`${own.address}/v1/me`, { headers })).json();
  expect(me.accounts).toMatchObject([{ id: 'grace', own: true, role: 'owner' }]);
  expect((await request.post(`${own.address}/v1/accounts`, { headers, data: { id: 'acme' } })).status()).toBe(200);
});

test('opening the link uses nothing up, its button does', async ({ own, page }) => {
  const link = await own.begin();
  await page.goto(link);
  await page.goto(link);
  await page.getByRole('button', { name: 'Sign in' }).click();
  await page.waitForURL(`${own.address}/`);
  expect((await page.request.get(`${own.address}/v1/me`)).status()).toBe(200);
  const again = await page.goto(link);
  expect(again!.status()).toBe(404);
  await expect(page.getByText('everytest server link')).toBeVisible();
});

test('ten that use a link at the same moment get one sign-in', async ({ own, request }) => {
  const secret = (await own.begin()).split('/').pop();
  const tries = Array.from({ length: 10 }, () => request.post(`${own.address}/v1/owner`, { data: { secret } }));
  const statuses = (await Promise.all(tries)).map(answer => answer.status());
  expect(statuses.filter(status => status === 200)).toHaveLength(1);
  expect(statuses.filter(status => status === 404)).toHaveLength(9);
});

test('a new link ends the one before, and signs in the same owner', async ({ own, request }) => {
  const id = async (link: string) => {
    const answer = await request.post(`${own.address}/v1/owner`, { data: { secret: link.split('/').pop() } });
    if (answer.status() !== 200) return answer.status();
    const { token } = await answer.json();
    return (await (await request.get(`${own.address}/v1/me`, { headers: { authorization: `Bearer ${token}` } })).json()).id;
  };
  const first = await own.begin();
  const second = linkIn((await own.run('server', 'link')).stdout);
  expect(await id(first)).toBe(404);
  const owner = await id(second);
  expect(owner).toEqual(expect.any(String));
  expect(await id(linkIn((await own.run('server', 'link', '--name', 'Joan')).stdout))).toBe(owner);
});

test('a link is over after 15 minutes', async ({ own, request, terminal }) => {
  const secret = (await own.begin()).split('/').pop();
  const later = `const { DatabaseSync } = require('node:sqlite');
    const store = new DatabaseSync(process.argv[1], { timeout: 5000 });
    const { expires } = store.prepare("SELECT expires FROM entries WHERE key = 'owner/link'").get();
    console.log(expires - Math.floor(Date.now() / 1000));
    store.prepare("UPDATE entries SET expires = expires - 900 WHERE key = 'owner/link'").run();`;
  const { stdout, stderr } = await terminal.exec(['node', '-e', later, join(own.folder, 'everytest.db')]);
  expect(Number(stdout), stderr).toBeGreaterThan(14 * 60);
  expect(Number(stdout)).toBeLessThanOrEqual(15 * 60);
  expect((await request.post(`${own.address}/v1/owner`, { data: { secret } })).status()).toBe(404);
});

test('keeps no link, only what proves it', async ({ own }) => {
  const secret = (await own.begin()).split('/').pop()!;
  const kept = ['everytest.db', 'everytest.db-wal', 'server.yml'].map(name => join(own.folder, name)).filter(existsSync);
  expect(kept.length).toBeGreaterThan(1);
  const all = kept.map(file => readFileSync(file, 'latin1')).join('\n');
  expect(all).toContain('owner/link');
  expect(all).not.toContain(secret);
});

test('asks in a terminal, and again after an answer that cannot be', async ({ own, terminal }) => {
  await terminal.run(`'${everytest}' server setup`, { cwd: own.folder, env: { USER: 'grace' } });
  await expect(terminal.getByText('Address [http://localhost:4300]:')).toBeVisible();
  await terminal.submit('http://tests.acme.com');
  await expect(terminal.getByText('has to begin with https://')).toBeVisible();
  await terminal.submit(own.address);
  await expect(terminal.getByText('Your name [grace]:')).toBeVisible();
  await terminal.submit('');
  await expect(terminal).toHaveExitCode(0);
  expect(readFileSync(join(own.folder, 'server.yml'), 'utf8')).toContain(own.address);
});

test('says what is wrong, what to do about it, and writes nothing', async ({ own }) => {
  const port = Number(new URL(own.address).port);
  const other = createServer().listen(port, '127.0.0.1');
  await new Promise(resolve => other.once('listening', resolve));
  const taken = await own.run('server', 'setup', '--address', own.address);
  await new Promise(resolve => other.close(resolve));
  expect(taken.stderr).toMatch(new RegExp(`another program uses port ${port} already.*--address http://localhost:\\d+`));

  const nothing = await own.run('server', 'setup');
  expect(nothing.stderr).toContain('--address https://tests.acme.com');
  const open = await own.run('server', 'setup', '--address', 'http://tests.acme.com');
  expect(open.stderr).toContain('has to begin with https://');
  for (const { exitCode } of [taken, nothing, open]) expect(exitCode).toBe(1);
  expect(existsSync(join(own.folder, 'server.yml'))).toBe(false);
});

test('names an address that nobody knows yet, and still goes on', async ({ own }) => {
  const listen = `127.0.0.1:${new URL(own.address).port}`;
  const { stdout, exitCode } = await own.run('server', 'setup', '--address', 'https://tests.invalid', '--listen', listen);
  expect(exitCode).toBe(0);
  expect(stdout).toContain('tests.invalid is not known on this computer');
  expect(linkIn(stdout)).toContain('https://tests.invalid/v1/owner/');
});

test('leaves a server.yml that is there as it is', async ({ own }) => {
  const file = join(own.folder, 'server.yml');
  writeFileSync(file, 'mine');
  const { stderr, exitCode } = await own.run('server', 'setup', '--address', own.address);
  expect(exitCode).toBe(1);
  expect(stderr).toContain('is there already');
  expect(readFileSync(file, 'utf8')).toBe('mine');
});

test('says how to sign in while only the owner can', async ({ own }) => {
  await own.begin();
  const { stderr, exitCode } = await own.run('login');
  expect(exitCode).toBe(1);
  expect(stderr).toContain('everytest server link');
});

test('a run says that the certificate of its server is what is wrong', async ({ terminal }, info) => {
  const folder = info.outputPath('run');
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, 'a.spec.ts'), "import { test } from 'everytest';\ntest('a', () => {});\n");
  execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-subj', '/CN=nobody', '-keyout', join(folder, 'key.pem'), '-out', join(folder, 'cert.pem')], { stdio: 'pipe' });
  const server = createSafeServer({ key: readFileSync(join(folder, 'key.pem')), cert: readFileSync(join(folder, 'cert.pem')) }, way => way.destroy());
  const port = await freePort();
  await new Promise<void>(ready => server.listen(port, '127.0.0.1', ready));
  try {
    const env = { HOME: folder, EVERYTEST_SERVER: `https://127.0.0.1:${port}`, EVERYTEST_KEY: 'anything' };
    const { stderr, exitCode } = await terminal.exec([everytest, 'check', '--on', 'everytest'], { cwd: folder, env });
    expect(stderr).toMatch(/cannot reach https:\/\/127\.0\.0\.1:\d+: .*certificate/i);
    expect(exitCode).toBe(1);
    // Waiting for it would not help.
    const since = Date.now();
    const here = await terminal.exec([everytest, 'check', '--no-session'], { cwd: folder, env });
    expect(here.stderr).toMatch(/! the server does not have all of this run: cannot reach .*certificate/i);
    expect(here.exitCode).toBe(0);
    expect(Date.now() - since).toBeLessThan(30_000);
  } finally {
    server.close();
  }
});

/** Something with a certificate that is no server of EveryTest. It was good until 10 days ago. */
async function expired(folder: string) {
  const day = (from: number) => `${new Date(Date.now() + from * 86_400_000).toISOString().replace(/[-:T]/g, '').slice(0, 14)}Z`;
  const at = (name: string) => join(folder, name);
  for (const name of ['index', 'openssl.cnf', 'serial']) writeFileSync(at(name), '');
  writeFileSync(at('serial'), '01\n');
  writeFileSync(at('openssl.cnf'), `[req]\nprompt=no\ndistinguished_name=name\n[name]\nCN=localhost\n[ca]\ndefault_ca=own\n[own]\ndatabase=${at('index')}\nserial=${at('serial')}\nnew_certs_dir=${folder}\ndefault_md=sha256\npolicy=any\n[any]\ncommonName=supplied\n`);
  const openssl = (...words: string[]) => execFileSync('openssl', [...words, '-config', at('openssl.cnf')], { stdio: 'pipe', cwd: folder });
  openssl('req', '-newkey', 'rsa:2048', '-nodes', '-keyout', 'late.key', '-out', 'late.csr');
  openssl('ca', '-batch', '-selfsign', '-keyfile', 'late.key', '-in', 'late.csr', '-out', 'late.pem', '-notext', '-startdate', day(-40), '-enddate', day(-10));
  return createSafeServer({ key: readFileSync(at('late.key')), cert: readFileSync(at('late.pem')) }, way => way.end('HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\nconnection: close\r\n\r\n'));
}

test('check tells another program from the server, and so does the server', async ({ own }) => {
  await own.run('server', 'setup', '--address', own.address);
  const port = Number(new URL(own.address).port);
  const other = createServer(way => way.end('HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n')).listen(port, '127.0.0.1');
  await new Promise(resolve => other.once('listening', resolve));
  try {
    const wrong = `another program uses 127.0.0.1:${port}`;
    expect((await own.run('server', 'check')).stdout).toContain(`✗ server: ${wrong}`);
    const { stderr, exitCode } = await own.run('server');
    expect(stderr).toContain(wrong);
    expect(exitCode).toBe(1);
    expect((await own.run('server', 'link')).stdout).toContain('is not where this server is');
  } finally {
    other.close();
  }
});

test('check says since when a certificate is over, and who renews it', async ({ own }) => {
  await own.begin();
  const port = await freePort();
  const proxy = (await expired(own.folder)).listen(port, '127.0.0.1');
  await new Promise(resolve => proxy.once('listening', resolve));
  try {
    const config = join(own.folder, 'server.yml');
    writeFileSync(config, readFileSync(config, 'utf8').replace(/address: .*/, `address: https://localhost:${port}`));
    const { stdout } = await own.run('server', 'check');
    expect(stdout).toContain('✓ server');
    expect(stdout).toMatch(/✗ address: cannot reach .* because of its certificate\n/);
    expect(stdout).toMatch(/✗ certificate: ended (9|10) days ago\. If the proxy in front gets it by itself.*If it is your own, put a new one there and start the proxy again/);
  } finally {
    proxy.close();
  }
});

test('check and a new link notice that the address leads to another server of EveryTest', async ({ own }, info) => {
  await own.begin();
  expect((await own.run('server', 'check')).stdout).toMatch(/✓ address: \S+ leads to this server, but only on this computer\. For others, set `address`/);
  const folder = info.outputPath('other');
  mkdirSync(folder);
  const config = join(own.folder, 'server.yml');
  const mine = readFileSync(config, 'utf8');
  const port = await freePort();
  writeFileSync(join(folder, 'server.yml'), mine.replace(/listen: .*/, `listen: 127.0.0.1:${port}`).replace(/address: .*/, `address: http://localhost:${port}`));
  const other = await started([everytest, 'server'], folder, {});
  try {
    writeFileSync(config, mine.replace(/address: .*/, `address: http://localhost:${port}`));
    const { stdout, exitCode } = await own.run('server', 'check');
    expect(stdout).toMatch(/✗ address: \S+ leads to another server of EveryTest, not to this one\. .*correct `address` in server\.yml/);
    expect(exitCode).toBe(1);
    expect((await own.run('server', 'link')).stdout).toContain('is not where this server is');
  } finally {
    await ended(other.process);
  }
});

test('a new link keeps the name of the owner', async ({ own }) => {
  await own.begin('Ada');
  const link = linkIn((await own.run('server', 'link')).stdout);
  expect((await own.run('login', '--link', link)).stdout).toContain('as Ada');
  const again = await own.run('server', 'link');
  expect((await own.run('login', '--link', linkIn(again.stdout))).stdout).toContain('as Ada');
});
