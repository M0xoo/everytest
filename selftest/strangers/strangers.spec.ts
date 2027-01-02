// Plugins that strangers wrote from the guide, in the place of ours. See README.md.
import { type ChildProcess, execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { expect, freePort, Project, test as base } from '../project';

const sha256 = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');

class Shop extends Project {
  running: ChildProcess[] = [];
  /** EveryTest without the plugins of ours that a stranger's stands in for. */
  everytest = this.at('bin/everytest');

  /** Puts programs of strangers into the project, as somebody who agreed to them. */
  take(...names: string[]) {
    const programs: Record<string, { sha256: string }> = {};
    for (const given of names) {
      const program = join(__dirname, 'programs', given);
      const name = basename(given).replace(/\.go$/, '');
      if (!given.endsWith('.go')) cpSync(program, this.at(`tools/${name}`));
      else execFileSync('go', ['build', '-o', this.at(`tools/${name}`), program], { env: { ...process.env, GOTOOLCHAIN: 'local', GO111MODULE: 'off' } });
      programs[`./tools/${name}`] = { sha256: sha256(readFileSync(this.at(`tools/${name}`))) };
    }
    this.write({ 'everytest.lock': JSON.stringify({ programs }) });
  }

  /** Starts a program that goes on, and answers what fits `ready` in what it says. */
  async start(command: string[], ready: RegExp, env: Record<string, string> = {}): Promise<string> {
    const child = spawn(command[0], command.slice(1), { cwd: this.directory, env: { ...process.env, ...env } });
    this.running.push(child);
    let said = '';
    return new Promise((resolve, reject) => {
      const hear = (data: Buffer) => {
        said += data;
        const found = said.match(ready);
        if (found) resolve(found[1]);
      };
      child.stdout.on('data', hear);
      child.stderr.on('data', hear);
      child.on('error', reject);
      child.on('exit', (code) => reject(new Error(`${command.join(' ')} ended with ${code}\n${said}`)));
    });
  }

  /** Stops the program that was started last. */
  async end() {
    const child = this.running.pop()!;
    if (child.exitCode !== null || child.signalCode !== null) return;
    const exit = new Promise((resolve) => child.once('exit', resolve));
    child.kill();
    await exit;
  }

  tests(env: Record<string, string> = {}, ...given: string[]) {
    return this.run([this.everytest, 'check', '--no-session', ...given], env);
  }
}

const test = base.extend<{ shop: Shop }>({
  shop: async ({ terminal }, use) => {
    const shop = new Shop(terminal);
    for (const name of ['EVERYTEST_KEY', 'GITHUB_ACTIONS', 'GITLAB_CI', 'CLAUDECODE', 'CURSOR_AGENT', 'GEMINI_CLI', 'GITHUB_ACTOR']) shop.env[name] = null;
    shop.env.CI = '1';
    mkdirSync(shop.at('bin'));
    for (const name of ['everytest', 'everytest-chromium', 'everytest-terminal']) {
      cpSync(join(dirname(process.env.EVERYTEST_UNDER_TEST!), name), shop.at(`bin/${name}`));
    }
    await use(shop);
    while (shop.running.length) await shop.end();
    rmSync(shop.directory, { recursive: true, force: true });
  },
});

const PAYS = `import { test } from 'everytest';
test('pays', async ({ page }) => {
  await page.setContent('<button>Place your order</button>');
  await page.getByRole('button', { name: 'Pay' }).click({ timeout: 300 });
});
`;

/** Signs in as somebody whom the page of the stranger's sign-in knows already, and makes a project. */
async function enter(shop: Shop, request: any, address: string) {
  const browser = '#!/bin/sh\nexec curl -sSL --retry 5 --retry-connrefused -c "$HOME/jar" "$1" -o "$HOME/page.txt"\n';
  shop.write({ 'browser/open': browser, 'browser/xdg-open': browser });
  for (const name of ['open', 'xdg-open']) chmodSync(shop.at(`browser/${name}`), 0o755);
  const home = shop.at('home');
  mkdirSync(home);
  const signedIn = await shop.run([shop.everytest, 'login'], {
    HOME: home,
    XDG_CONFIG_HOME: join(home, '.config'),
    PATH: `${shop.at('browser')}:${process.env.PATH}`,
    EVERYTEST_SERVER: address,
    CI: null,
  });
  expect(signedIn.said).toContain(`signed in to ${address} as Ada`);
  const { token } = JSON.parse(shop.read('home/.config/everytest/servers.json'))[address];
  const headers = { authorization: `Bearer ${token}` };
  const ask = async (method: string, path: string, data?: object) => {
    const answer = await request.fetch(`${address}/v1${path}`, { method, headers, ...(data ? { data } : {}) });
    expect(answer.status(), await answer.text()).toBe(200);
    return answer.json();
  };
  const account = (await ask('GET', '/me')).accounts[0].id;
  await ask('POST', `/accounts/${account}/projects`, { id: 'shop' });
  return { ask, account, headers };
}

test('a server keeps runs and pictures, and lets people and CI jobs in', async ({ shop, request }) => {
  shop.take('storage.py', 'files.pl', 'sign-in.rb', 'ci.rb');
  const keys = { SIGN_IN_KEY: 'key-of-the-page', CI_KEY: 'key-of-the-service' };
  const [port, page] = [await freePort(), await freePort()];
  const address = `http://127.0.0.1:${port}`;
  shop.write({
    'server.yml': `listen: 127.0.0.1:${port}
storage: { plugin: ./tools/storage.py, folder: entries }
files: { plugin: ./tools/files.pl, folder: pictures }
sign-in:
  acme: { plugin: ./tools/sign-in.rb, title: Acme, page: "http://127.0.0.1:${page}/?as=ada", key: { secret: SIGN_IN_KEY } }
ci:
  acme: { plugin: ./tools/ci.rb, issuer: acme-ci, key: { secret: CI_KEY } }
`,
    'a.spec.ts': PAYS,
  });
  const programs = join(__dirname, 'programs');
  const service = await shop.start(['ruby', join(programs, 'ci-service.rb')], /^(\d+)\n/, keys);
  shop.running.push(spawn('ruby', [join(programs, 'sign-in-page.rb'), `${page}`], { env: { ...process.env, ...keys }, stdio: 'ignore' }));
  const serve = () => shop.start([shop.everytest, 'server'], /listening on (http:\S+)/, keys);
  await serve();

  const { ask, account, headers } = await enter(shop, request, address);

  const tokenOf = async (audience: string) => {
    const claims = { audience, repository: 'acme/shop', repository_id: '7' };
    return (await request.post(`http://127.0.0.1:${service}/token`, { data: claims })).text();
  };
  const send = (token: string) =>
    shop.tests({ EVERYTEST_SERVER: address, EVERYTEST_PROJECT: `${account}/shop`, EVERYTEST_ID_TOKEN: token });
  const runs = async () => (await ask('GET', `/accounts/${account}/runs`)).runs;
  const good = await tokenOf(address);
  // Nobody allowed this repository yet.
  await send(good);
  expect(await runs()).toEqual([]);
  await ask('POST', `/accounts/${account}/repositories`, { name: 'acme/shop' });
  await send(`${good.slice(0, -4)}AAAA`);
  await send(await tokenOf('https://elsewhere.example'));
  expect(await runs()).toEqual([]);
  rmSync(shop.at('.everytest'), { recursive: true });
  const sent = await send(good);
  expect(sent.exitCode, sent.said).toBe(1);
  const id = /This run: \S+\/runs\/(r_[\w-]{22})\n/.exec(sent.stderr)?.[1];
  expect(id, sent.stderr).toBeTruthy();

  // Another program with the same store knows only what the strangers' programs kept.
  await shop.end();
  await serve();
  expect(await runs()).toMatchObject([{ id, project: 'shop', state: 'failed', tests: 1, failed: 1, by: { kind: 'ci' } }]);
  const [folder] = readdirSync(shop.at('.everytest/runs')).filter((name) => name !== '.gitignore');
  const pictures = readdirSync(shop.at(`.everytest/runs/${folder}/pictures`));
  expect(pictures.length).toBeGreaterThan(0);
  for (const name of pictures) {
    const picture = readFileSync(shop.at(`.everytest/runs/${folder}/pictures/${name}`));
    const got = await request.get(`${address}/v1/runs/${id}/pictures/${name}`, { headers });
    expect(await got.body()).toEqual(picture);
    expect(readFileSync(shop.at(`pictures/blobs/${sha256(picture)}`))).toEqual(picture);
  }
});

test('a server gets its machines from a rack', async ({ shop, request }) => {
  test.setTimeout(120_000);
  shop.take('machines.py', 'sign-in.rb');
  cpSync(join(dirname(process.env.EVERYTEST_UNDER_TEST!), 'everytest-cloud'), shop.at('bin/everytest-cloud'));
  cpSync(join(dirname(process.env.EVERYTEST_UNDER_TEST!), 'everytest-storage'), shop.at('bin/everytest-storage'));
  const keys = { SIGN_IN_KEY: 'key-of-the-page' };
  const [port, page] = [await freePort(), await freePort()];
  const address = `http://127.0.0.1:${port}`;
  // The path of a socket has to be short.
  const rack = mkdtempSync('/tmp/rack-');
  shop.write({
    'server.yml': `listen: 127.0.0.1:${port}
storage: { plugin: storage, file: everytest.db }
machines: { plugin: ./tools/machines.py, socket: ${rack}/socket }
sign-in:
  acme: { plugin: ./tools/sign-in.rb, title: Acme, page: "http://127.0.0.1:${page}/?as=ada", key: { secret: SIGN_IN_KEY } }
`,
    'project/a.spec.ts': "import { expect, test } from 'everytest';\ntest('is there', () => { console.log(`home ${process.env.HOME}`); });\ntest('fails', () => { expect(1 + 1).toBe(3); });\n",
    'project/everytest.config.ts': 'export default {};\n',
  });
  const programs = join(__dirname, 'programs');
  try {
    await shop.start(['python3', join(programs, 'rack.py'), `${rack}/socket`, `${rack}/machines`], /(listening)/);
    shop.running.push(spawn('ruby', [join(programs, 'sign-in-page.rb'), `${page}`], { env: { ...process.env, ...keys }, stdio: 'ignore' }));
    await shop.start([shop.everytest, 'server'], /listening on (http:\S+)/, keys);
    const { ask, account } = await enter(shop, request, address);
    const { key } = await ask('POST', `/accounts/${account}/keys`, { project: 'shop', name: 'here' });
    const env = { EVERYTEST_SERVER: address, EVERYTEST_KEY: key };
    const { said, exitCode } = await shop.run(['sh', '-c', 'cd project && exec "$0" check --on everytest --no-session', shop.everytest], env);
    expect(exitCode, said).toBe(1);
    expect(said).toContain('1 failed, 1 passed');
    expect(said).toMatch(/home (\/private)?\/tmp\/rack-/);
    // The machine is given back, and what it left is here.
    await expect.poll(() => readdirSync(`${rack}/machines`)).toEqual(['machines.json']);
  } finally {
    while (shop.running.length) await shop.end();
    rmSync(rack, { recursive: true, force: true });
  }
});

test('another way leads to the machine of a server', async ({ shop, request }) => {
  test.setTimeout(120_000);
  shop.take('sign-in.rb', 'way.py', '../../server/machines.mjs');
  cpSync(join(dirname(process.env.EVERYTEST_UNDER_TEST!), 'everytest-storage'), shop.at('bin/everytest-storage'));
  const keys = { SIGN_IN_KEY: 'key-of-the-page' };
  const [port, page] = [await freePort(), await freePort()];
  const address = `http://127.0.0.1:${port}`;
  const machines = mkdtempSync('/tmp/em-');
  shop.write({
    'server.yml': `listen: 127.0.0.1:${port}
storage: { plugin: storage, file: everytest.db }
machines: { plugin: ./tools/machines.mjs, place: ${machines} }
sign-in:
  acme: { plugin: ./tools/sign-in.rb, title: Acme, page: "http://127.0.0.1:${page}/?as=ada", key: { secret: SIGN_IN_KEY } }
`,
    'project/a.spec.ts': "import { expect, test } from 'everytest';\ntest('is there', () => { console.log(`home ${process.env.HOME}`); });\ntest('fails', () => { expect(1 + 1).toBe(3); });\n",
    'project/everytest.config.ts': 'export default {};\n',
    'project/machines.yml': 'everytest:\n  machines: server\n  connection: { plugin: ./tools/way.py }\n',
    'project/everytest.lock': shop.read('everytest.lock'),
  });
  cpSync(shop.at('tools/way.py'), shop.at('project/tools/way.py'));
  try {
    await shop.start(['node', join(__dirname, '../server/door.mjs'), machines], /(listening)/);
    shop.running.push(spawn('ruby', [join(__dirname, 'programs/sign-in-page.rb'), `${page}`], { env: { ...process.env, ...keys }, stdio: 'ignore' }));
    await shop.start([shop.everytest, 'server'], /listening on (http:\S+)/, keys);
    const { ask, account } = await enter(shop, request, address);
    const { key } = await ask('POST', `/accounts/${account}/keys`, { project: 'shop', name: 'here' });
    const env = { EVERYTEST_SERVER: address, EVERYTEST_KEY: key, STRAIGHT_TRACE: '1' };
    const { said, exitCode } = await shop.run(['sh', '-c', 'cd project && exec "$0" check --on everytest --no-session', shop.everytest], env);
    expect(exitCode, said).toBe(1);
    expect(said).toContain('1 failed, 1 passed');
    expect(said).toMatch(/home (\/private)?\/tmp\/em-/);
    // What it says itself: nothing else could have gone there.
    expect(said).toMatch(/straight: session 1 of run \S+ connected to 127\.0\.0\.1:/);
    expect(said).not.toContain(key);
  } finally {
    while (shop.running.length) await shop.end();
    for (const name of readdirSync(machines)) if (name.endsWith('.home')) rmSync(readFileSync(join(machines, name), 'utf8'), { recursive: true, force: true });
    rmSync(machines, { recursive: true, force: true });
  }
});

test('tests run on another machine, and what they leave comes back', async ({ shop }) => {
  shop.take('connection.py');
  const port = await freePort();
  await shop.start(['python3', join(__dirname, 'programs/other-machine.py'), `${port}`, 'machine', 'key'], /(listening)/);
  shop.write({
    'machines.yml': `office:\n  connection: { plugin: ./tools/connection.py, port: ${port}, key: key }\n`,
    'a.spec.ts': `import { writeFileSync } from 'node:fs';
import { expect, test } from 'everytest';
test('writes', ({}, info) => writeFileSync(info.outputPath('home.txt'), process.env.HOME!));
test('fails', () => { expect(1 + 1).toBe(3); });
`,
  });
  const { said, exitCode } = await shop.tests({}, '--on', 'office');
  expect(exitCode, said).toBe(1);
  expect(said).toContain('1 failed, 1 passed');
  const [folder] = readdirSync(shop.at('test-results')).filter((name) => existsSync(shop.at(`test-results/${name}/home.txt`)));
  expect(shop.read(`test-results/${folder}/home.txt`)).toBe(shop.at('machine'));
});

test('a password comes from an encrypted file, and nobody reads it', async ({ shop }) => {
  shop.take('secrets.rb');
  const key = { VAULT_KEY: 'key-of-the-file' };
  const password = `marked-horse-${process.pid}`;
  const encrypt = ['enc', '-aes-256-cbc', '-pbkdf2', '-md', 'sha256', '-pass', 'env:VAULT_KEY', '-out', shop.at('secrets.enc')];
  execFileSync('openssl', encrypt, { input: JSON.stringify({ SHOP_PASSWORD: password }), env: { ...process.env, ...key } });
  shop.write({
    'everytest.config.ts': `export default {
  secrets: './tools/secrets.rb',
  use: { terminalOptions: { env: { PASSWORD: { secret: 'SHOP_PASSWORD' } } } },
};
`,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('signs in', async ({ terminal }) => {
  expect((await terminal.exec(['sh', '-c', 'test "$PASSWORD" = marked-horse-"$((${process.pid - 11} + 11))"'])).exitCode).toBe(0);
});
test('fails', async ({ terminal }) => {
  expect((await terminal.exec(['sh', '-c', 'echo "with $PASSWORD"'])).stdout).toBe('nothing');
});
`,
  });
  const { said, exitCode } = await shop.tests(key);
  expect(exitCode, said).toBe(1);
  expect(said).toContain('1 failed, 1 passed');
  expect(said).toContain('with •••');
  expect(said).not.toContain('marked-horse');
  const without = await shop.tests({ VAULT_KEY: 'another' });
  expect(without.said).toContain('is VAULT_KEY the right key?');
  expect(without.exitCode).toBe(1);
});

test('a page without scripts takes the place of html', async ({ shop }) => {
  shop.take('report.py');
  shop.write({
    'everytest.config.ts': "export default { retries: 1, reporter: 'html', plugins: { html: './tools/report.py' }, use: { screenshot: 'only-on-failure' } };\n",
    'a.spec.ts': `${PAYS}
test('comes later', ({}, info) => { if (!info.retry) throw new Error('not yet'); });
test.skip('is left out', () => {});
test('is known to fail', () => { test.fail(); throw new Error('known'); });
test('holds', () => {});
`,
  });
  const { said, exitCode } = await shop.tests();
  expect(exitCode, said).toBe(1);
  expect(existsSync(shop.at('playwright-report'))).toBe(false);
  const page = shop.read('report.html');
  expect(page).not.toContain('<script');
  expect(page).toMatch(/data:image\/(png|jpeg);base64,/);
  for (const title of ['pays', 'comes later', 'is left out', 'is known to fail', 'holds']) expect(page).toContain(title);
  for (const outcome of ['1 failed', '1 passed at a later try', '1 skipped', '1 failed as expected', '1 passed']) expect(page).toContain(outcome);
});

test('a sandbox of macOS keeps its setup, and lets no test look outside', async ({ shop }) => {
  test.skip(process.platform !== 'darwin', 'sandbox-exec is a program of macOS');
  shop.take('seatbelt.py');
  // Not in the project, whose files are copied into each machine.
  const machines = `${shop.directory}-machines`;
  shop.write({
    'everytest.yml': `sandbox:
  machine: { plugin: ./tools/seatbelt.py, folder: ${machines} }
  setup:
    run: echo done >> "$HOME/setups"
    when: [everytest.yml]
`,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('inside', async ({ terminal }) => {
  await terminal.run('wc -l < "$HOME/setups"');
  await expect(terminal.getByText('1')).toBeVisible();
});
test('outside', async ({ terminal }) => {
  await terminal.run('cat ${shop.at('everytest.lock')}');
  await expect(terminal).toHaveExitCode(0, { timeout: 300 });
});
`,
  });
  for (const setups of [1, 0]) {
    const { said, exitCode } = await shop.tests();
    expect(said.match(/Set up in /g) ?? []).toHaveLength(setups);
    expect(said).toContain('1 failed, 1 passed');
    expect(said).toContain('everytest.lock: Operation not permitted');
    expect(exitCode).toBe(1);
  }
  rmSync(machines, { recursive: true });
});

test('another browser takes the place of chromium', async ({ shop }) => {
  rmSync(shop.at('bin/everytest-chromium'));
  cpSync(join(__dirname, 'programs/browser'), shop.at('tools/browser'), { recursive: true });
  const files = readdirSync(shop.at('tools/browser')).map((name) => JSON.stringify([name, sha256(readFileSync(shop.at(`tools/browser/${name}`)))]));
  shop.write({
    'everytest.lock': JSON.stringify({ programs: { './tools/browser': { sha256: sha256(Buffer.from(files.sort().join('\n'))) } } }),
    'everytest.config.ts': "export default { plugins: { chromium: './tools/browser' } };\n",
    'shop.spec.ts': `import { expect, test } from 'everytest';
test.beforeEach(async ({ page }) => {
  await page.goto('data:text/html,<title>Shop</title><label>Name <input></label><button onclick="o.textContent = \\'Hello \\' + document.querySelector(\\'input\\').value">Greet</button><output id=o></output>');
  await page.getByLabel('Name').fill('Ada');
  await page.getByRole('button', { name: 'Greet' }).click();
});
test('greets Ada', async ({ page }) => {
  await expect(page.getByRole('status')).toHaveText('Hello Ada');
  await expect(page).toHaveTitle('Shop');
  expect(await page.evaluate(() => 1 + 1)).toBe(2);
});
test('greets Bob', async ({ page }) => {
  await expect(page.getByRole('status')).toHaveText('Hello Bob', { timeout: 300 });
});
test('mocks', async ({ page }) => {
  await page.route('**/*', (route) => route.abort());
});
`,
  });
  const { said, exitCode } = await shop.tests();
  expect(said).toContain('2 failed, 1 passed');
  expect(said).toMatch(/Received: +'Hello Ada'/);
  expect(said).toContain('page.route(): the browser answered `hold_requests`, which the test needs, with: ');
  expect(exitCode).toBe(1);
});

test('letters arrive at a mail server that takes the place of mail', async ({ shop }) => {
  shop.take('mail.py');
  shop.write({
    'everytest.config.ts': "export default { plugins: { mail: './tools/mail.py' } };\n",
    'send.py': `import smtplib, sys
host, port = sys.argv[1].split('//')[1].rsplit(':', 1)
letter = 'Subject: Welcome\\r\\n\\r\\nGo to https://shop.example/in?code=42.\\r\\n'
with smtplib.SMTP(host, int(port), local_hostname='shop.example') as server:
    server.sendmail('shop@shop.example', ['ada@shop.example'], letter)
`,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('welcomes Ada', async ({ mail, terminal }) => {
  expect((await terminal.exec(['python3', 'send.py', await mail.address()])).exitCode).toBe(0);
  await expect(mail.to('ada@shop.example')).toHaveMessages([{ from: 'shop@shop.example', subject: 'Welcome' }]);
  expect(await mail.to('ada@shop.example').link()).toBe('https://shop.example/in?code=42');
  await expect(mail.to('bob@shop.example')).toBeEmpty();
});
test('welcomes Bob', async ({ mail }) => {
  await expect(mail.to('bob@shop.example')).toHaveCount(1, { timeout: 300 });
});
`,
  });
  const { said, exitCode } = await shop.tests();
  expect(exitCode, said).toBe(1);
  expect(said).toContain('1 failed, 1 passed');
  expect(said).toMatch(/✗.*welcomes Bob/);
});

test('a test looks into a Git repository', async ({ shop }) => {
  shop.take('git.go');
  shop.write({
    'everytest.config.ts': "export default { plugins: { git: './tools/git' } };\n",
    'a.spec.ts': `import { expect, test } from 'everytest';
const ada = { name: 'Ada', email: 'ada@shop.example' };
test('merges a branch', async ({ git }) => {
  await git.write('readme.md', 'hello\\n');
  await git.commit('start', ada);
  await git.branch('feature');
  await git.write('src/a.txt', 'one\\n');
  await git.commit('add a', { name: 'Bob', email: 'bob@shop.example' });
  await git.switch('main');
  await expect(git).not.toHaveCommit('main', 'add a');
  await git.merge('feature', ada);
  await expect(git).toHaveCommit('main', 'add a');
  await expect(git).toHaveFile('main', 'src/a.txt', 'one\\n');
  expect((await git.log('main')).map((commit: any) => commit.name)).toContain('Bob');
});
test('waits for a release', async ({ git }) => {
  await git.write('readme.md', 'hello\\n');
  await git.commit('start', ada);
  await expect(git).toHaveCommit('main', 'release', { timeout: 300 });
});
`,
  });
  const { said, exitCode } = await shop.tests();
  expect(exitCode, said).toBe(1);
  expect(said).toContain('1 failed, 1 passed');
  expect(said).toMatch(/✗.*waits for a release/);
});

test('features become tests, each row of a table too', async ({ shop }) => {
  shop.take('gherkin.pl');
  shop.write({
    'everytest.config.ts': "export default { formats: ['./tools/gherkin.pl'] };\n",
    'greet.feature': `Feature: Greeting
  Background:
    Given I run \`printf 'Name? '; read n; echo "Hello $n"\`

  Scenario: asks for a name
    Then I see "Name?"
    When I submit "Ada"
    Then I see "Hello Ada"
    And it exits with code 0

  Scenario Outline: greets <who>
    When I submit "<who>"
    Then I see "Hello <greeted>"

    Examples:
      | who   | greeted |
      | Grace | Grace   |
      | Linus | Nobody  |
`,
  });
  const { said, exitCode } = await shop.tests({}, '--timeout', '5000');
  expect(exitCode, said).toBe(1);
  expect(said).toContain('1 failed, 2 passed');
  expect(said).toMatch(/✗.*greets Linus/);
});

test('a format runs its tests itself', async ({ shop }) => {
  shop.take('shell.go');
  shop.write({
    'everytest.config.ts': "export default { formats: ['./tools/shell'] };\n",
    'math.test.sh': `test_addition() {
  [ $((2 + 3)) -eq 5 ]
}
test_wrong() {
  echo "expected 6"
  [ $((2 + 3)) -eq 6 ]
}
`,
  });
  const { said, exitCode } = await shop.tests();
  expect(exitCode, said).toBe(1);
  expect(said).toContain('1 failed, 1 passed');
  expect(said).toMatch(/✗.*wrong/);
  expect(said).toContain('expected 6');
});

test('an agent repairs a test, and one that changes the app is refused', async ({ shop }) => {
  shop.take('agent.py');
  shop.write({
    'everytest.config.ts': 'export default {};\n',
    'slow.py': "import time\n\ntime.sleep(1)\nprint('Order 1042 placed')\n",
    'receipt.py': "print('Totl: 12')\n",
    'order.spec.ts': `import { expect, test } from 'everytest';

test('places the order', async ({ terminal }) => {
  await terminal.run('python3 slow.py');
  expect(await terminal.output()).toContain('Order 1042 placed');
});
`,
    'total.spec.ts': `import { expect, test } from 'everytest';

test('prints the total', async ({ terminal }) => {
  await terminal.run('python3 receipt.py');
  await expect(terminal.getByText('Total: 12')).toBeVisible({ timeout: 500 });
});
`,
  });
  for (const words of ['init --quiet', 'add --all', '-c user.name=a -c user.email=a@example.com commit --quiet -m start']) {
    expect((await shop.run(['git', ...words.split(' ')])).exitCode).toBe(0);
  }
  expect((await shop.tests()).said).toContain('2 failed');
  const fix = (title: string) => {
    const run = `run=python3 "${join(__dirname, 'programs/mender.py')}"`;
    return shop.run([shop.everytest, 'fix', '--agent', './tools/agent.py', '--option', run, title]);
  };
  const repaired = await fix('places the order');
  expect(repaired.exitCode, repaired.stdout + repaired.stderr).toBe(0);
  expect(repaired.stdout).toContain('Proven');
  expect(shop.read('.everytest/fix/repair.patch')).toContain('+  await terminal.waitForExit();');

  const refused = await fix('prints the total');
  expect(refused.exitCode, refused.stdout + refused.stderr).toBe(1);
  expect(refused.stdout).toContain('Only files of tests may change');
  expect(shop.read('receipt.py')).toContain('Totl');
});

test('Studio has a page of a stranger, and a button next to a failed test', async ({ shop }) => {
  shop.take('quarantine.rb');
  shop.write({ 'everytest.config.ts': "export default { studio: [{ plugin: './tools/quarantine.rb', file: 'aside.txt' }] };\n" });
  const env = Object.fromEntries(Object.entries({ ...process.env, ...shop.env, USER: 'ada' }).filter(([, value]) => value !== null)) as NodeJS.ProcessEnv;
  // As Studio talks to its plugins.
  const pages = spawn(shop.everytest, ['pages'], { cwd: shop.directory, env, stdio: ['pipe', 'pipe', 'inherit'] });
  shop.running.push(pages);
  let said = '';
  pages.stdout.on('data', (data) => (said += data));
  const next = async () => {
    await expect.poll(() => said, { timeout: 20_000 }).toContain('\n');
    const [line] = said.split('\n', 1);
    said = said.slice(line.length + 1);
    return JSON.parse(line);
  };
  expect(await next()).toEqual({ plugins: ['./tools/quarantine.rb'] });
  let id = 0;
  const ask = async (action: string, params?: object) => {
    pages.stdin.write(`${JSON.stringify({ id: ++id, plugin: 0, action, params })}\n`);
    const { id: of, result, error } = await next();
    expect(of).toBe(id);
    return error ?? result;
  };
  const about = { test: { file: 'checkout.spec.ts', line: 4, titles: ['places an order'], status: 'failed', error: 'no element matches' } };
  const name = 'checkout.spec.ts › places an order';
  expect(await ask('start')).toEqual({ pages: { pages: [{ id: 'quarantine', name: 'Quarantine' }] } });
  expect((await ask('about', about)).blocks).toContainEqual({ block: 'action', id: 'aside', name: 'Put it aside' });
  const press = { action: 'aside', press: 'p1', about };
  expect(await ask('act', press)).toEqual({ said: `${name} is put aside` });
  expect(await ask('act', press)).toEqual({ said: `${name} is put aside` });
  expect(shop.read('aside.txt').split('\n').slice(1)).toEqual([`${name}\tfailed: no element matches\tada`, '']);
  const { blocks } = await ask('page', { page: 'quarantine' });
  expect(blocks).toContainEqual(expect.objectContaining({ block: 'list', rows: [expect.objectContaining({ text: name, more: 'by ada: failed: no element matches' })] }));
  expect((await ask('about', about)).blocks).toContainEqual({ block: 'action', id: 'back', name: 'Take it back' });
  expect(await ask('act', { action: 'back', press: 'p2', about })).toEqual({ said: `${name} is taken back` });
  expect(shop.read('aside.txt')).not.toContain(name);
});
