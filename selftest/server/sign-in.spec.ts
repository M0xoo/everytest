// Signing in and out, and what somebody else can do with a link, a code or the files of the server.
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { freePort } from '../project';
import { ended, everytest, expect, next, onDisk, SECRET, serve, started, test } from './team';

const bearer = (token?: string) => ({ headers: { authorization: `Bearer ${token}` } });
const hash = (secret: string) => createHash('sha256').update(secret).digest('base64url');

test('signs in through the browser, and out again', async ({ server, person, request }) => {
  const ada = person('ada');
  const signedIn = await ada.run(['login']);
  expect(signedIn.stderr).toBe('');
  expect(signedIn.stdout).toContain(`signed in to ${server.address} as ada`);
  expect(signedIn.exitCode).toBe(0);
  expect(readFileSync(join(ada.home, 'page.txt'), 'utf8')).toContain('go back to your terminal');
  expect(statSync(join(ada.home, '.config/everytest/servers.json')).mode & 0o777).toBe(0o600);

  const token = ada.token();
  expect(await (await request.get(`${server.address}/v1/me`, bearer(token))).json()).toMatchObject({ name: 'ada' });
  expect((await ada.run(['logout'])).stdout).toContain('signed out');
  expect(ada.token()).toBeUndefined();
  expect((await request.get(`${server.address}/v1/me`, bearer(token))).status()).toBe(401);
});

test('knows a person again, and tells two apart', async ({ server, person, request }) => {
  const id = async (name: string) => {
    const somebody = person(name);
    expect((await somebody.run(['login'])).exitCode).toBe(0);
    return (await (await request.get(`${server.address}/v1/me`, bearer(somebody.token()))).json()).id;
  };
  const grace = await id('grace');
  expect(await id('grace')).toBe(grace);
  expect(await id('joan')).not.toBe(grace);
});

test('says why somebody is not signed in', async ({ person }) => {
  const nobody = person('nobody');
  const { stderr, exitCode } = await nobody.run(['login'], { PERSON: '' });
  expect(stderr).toContain('you are not signed in: Nobody agreed to this');
  expect(exitCode).toBe(1);
  expect(existsSync(join(nobody.home, '.config/everytest/servers.json'))).toBe(false);
});

test('a code is worth nothing without the secret of the command, and works once', async ({ server, request }) => {
  const secret = 'only the command knows this';
  let page = await next(request, `${server.address}/v1/sign-in/stand-in?port=9&challenge=${hash(secret)}`);
  page = await next(request, page, 'katherine');
  const back = page;
  page = await next(request, page);
  expect(page).toMatch(/^http:\/\/127\.0\.0\.1:9\/\?code=/);
  const code = new URL(page).searchParams.get('code');
  const claim = (secret: string) => request.post(`${server.address}/v1/tokens`, { data: { code, secret } });
  expect((await claim('a guess')).status()).toBe(401);
  expect((await claim(secret)).status()).toBe(200);
  expect((await claim(secret)).status()).toBe(401);
  // Nor does the address that the service sent the browser to.
  expect((await request.get(back, { maxRedirects: 0 })).status()).toBe(400);
});

test('two that claim one code at the same time get one token', async ({ server, request }) => {
  const secret = 'only the command knows this';
  let page = await next(request, `${server.address}/v1/sign-in/stand-in?port=9&challenge=${hash(secret)}`);
  page = await next(request, await next(request, page, 'mary'));
  const code = new URL(page).searchParams.get('code');
  const claims = Array.from({ length: 10 }, () => request.post(`${server.address}/v1/tokens`, { data: { code, secret } }));
  const statuses = (await Promise.all(claims)).map(answer => answer.status());
  expect(statuses.filter(status => status === 200)).toHaveLength(1);
  expect(statuses.filter(status => status === 401)).toHaveLength(9);
});

test('refuses what no command sends', async ({ server, request }) => {
  const refused: [string, number][] = [
    [`/v1/sign-in/stand-in?challenge=${hash('a')}`, 400],
    ['/v1/sign-in/stand-in?port=9', 400],
    [`/v1/sign-in/stand-in?port=0&challenge=${hash('a')}`, 400],
    [`/v1/sign-in/stand-in?port=evil.example&challenge=${hash('a')}`, 400],
    [`/v1/sign-in/other?port=9&challenge=${hash('a')}`, 404],
    ['/v1/signed-in/stand-in?code=a&state=b', 400],
    ['/v1/me', 401],
    ['/v1/nothing', 404],
    ['/-/nothing', 404],
  ];
  for (const [path, status] of refused) {
    expect((await request.get(server.address + path, { maxRedirects: 0 })).status(), path).toBe(status);
  }
  const large = await request.post(`${server.address}/v1/tokens`, { data: { code: 'a'.repeat(100_000), secret: '' } });
  expect(large.status()).toBe(400);
});

test('keeps people signed in when it starts again, and no secret in its files', async ({ shape, server, person, request }) => {
  const dorothy = person('dorothy');
  expect((await dorothy.run(['login'])).exitCode).toBe(0);
  const token = dorothy.token()!;
  await server.stop();
  if (shape !== 'aws') {
    const content = onDisk(server);
    expect(content).toContain('dorothy');
    expect(content.includes(token), 'the token is in the files').toBe(false);
    expect(content.includes(SECRET), 'the secret is in the files').toBe(false);
  }
  await server.start();
  expect((await request.get(`${server.address}/v1/me`, bearer(token))).status()).toBe(200);
});

test('says what is missing', async ({ server, person }) => {
  const alan = person('alan');
  const open = await alan.run(['login', '--server', 'http://tests.example.com']);
  expect(open.stderr).toContain('has to begin with https://');
  const other = await alan.run(['login', '--with', 'github']);
  expect(other.stderr).toContain('has no github to sign in with, only stand-in');
  // On a port of its own, as the server that runs has the other one.
  const config = readFileSync(join(server.folder, 'server.yml'), 'utf8').replace(/listen: .*/, 'listen: 127.0.0.1:0');
  writeFileSync(join(alan.home, 'server.yml'), config);
  const none = await alan.run(['server'], { ...server.env, STAND_IN_SECRET: '' });
  expect(none.stderr).toMatch(/the variable STAND_IN_SECRET is not set.*with Docker in \.env/);
  expect(none.exitCode).toBe(1);
});

test('the log says that the secret of the server is wrong, once', async ({ request }) => {
  const own = await serve('server');
  await own.stop();
  const { process: running, address } = await started([everytest, 'server'], own.folder, { ...own.env, STAND_IN_SECRET: 'another' });
  let log = '';
  running.stderr!.on('data', data => (log += data));
  try {
    for (const _ of [1, 2]) {
      const service = await next(request, `${address}/v1/sign-in/stand-in?port=9&challenge=${hash('x')}`);
      await next(request, await next(request, service, 'rosa'));
    }
    await expect.poll(() => log).toContain('! sign-in with stand-in: the client or its secret is wrong');
    expect(log.match(/sign-in with stand-in/g)).toHaveLength(1);
    expect(log).not.toContain('another');
  } finally {
    await ended(running);
    await own.end();
  }
});

test('says which sign-in service cannot be reached, and nobody gets to read a program', async ({ request, terminal }) => {
  const own = await serve('server');
  try {
    await own.stop();
    const config = join(own.folder, 'server.yml');
    const away = `http://127.0.0.1:${await freePort()}/token`;
    writeFileSync(config, readFileSync(config, 'utf8').replace(/token-url: .*/, `token-url: ${away}`));
    await own.start();
    const { stdout } = await terminal.exec([everytest, 'server', 'check'], { cwd: own.folder, env: own.env });
    expect(stdout).toMatch(new RegExp(`✗ sign-in with stand-in: cannot reach ${away}: .*refused`, 'i'));
    const service = await next(request, `${own.address}/v1/sign-in/stand-in?port=9&challenge=${hash('x')}`);
    const back = new URL(await next(request, await next(request, service, 'rosa')));
    expect(back.searchParams.get('error')).toBe('signing in does not work right now. Whoever runs this server has to mend that, and its log says how');
  } finally {
    await own.end();
  }
});
