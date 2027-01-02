// The app stays on this computer and the tests run on another one.
import { createHash } from 'node:crypto';
import { createServer } from 'node:net';
import { test, expect, type Office } from './office';

const HERE = ['check', '--on', 'office', '--app-here', '--no-session'];

const freePort = () =>
  new Promise<number>(resolve => {
    const server = createServer().listen(0, '127.0.0.1', () => {
      const { port } = server.address() as { port: number };
      server.close(() => resolve(port));
    });
  });

/**
 * A shop that writes down what it hears and where it runs. The other machine is this one too, so the shop has only the newer
 * address, and the older one leads to it through the connection or nowhere.
 */
async function shop(office: Office, tests: string) {
  const port = await freePort();
  office.write({
    'server.mjs': `import { createServer } from 'node:http';
import { appendFileSync } from 'node:fs';
const say = text => appendFileSync('heard.log', text + '\\n');
say('runs in ' + process.cwd());
createServer((request, response) => {
  let body = '';
  request.on('data', data => (body += data)).on('end', () => {
    // The browser asks for an icon when it finds the time.
    if (!['/', '/favicon.ico'].includes(request.url)) say(request.method + ' ' + request.url + ' ' + body.length);
    if (request.url === '/large') return response.end(Buffer.alloc(5_000_000, 'lamp '));
    response.setHeader('content-type', 'text/html');
    response.end('<h1>Shop</h1><button onclick="fetch(\\'/buy\\', { method: \\'POST\\', body: \\'x\\'.repeat(3000000) }).then(() => this.textContent = \\'Bought\\')">Buy</button>');
  });
}).listen(${port}, '::1');
`,
    '.gitignore': '.everytest/\ntest-results/\nheard.log\n',
    'everytest.config.ts': `import { defineConfig } from 'everytest';
const host = process.env.EVERYTEST_ON ? '127.0.0.1' : '[::1]';
export default defineConfig({
  testDir: 'tests',
  webServer: { command: 'node server.mjs', url: 'http://[::1]:${port}/' },
  use: { baseURL: 'http://' + host + ':${port}' },
});
`,
    'tests/sums.spec.ts': tests,
  });
  const heard = () => (office.has('heard.log') ? office.read('heard.log').trim().split('\n') : []);
  return { port, heard };
}

test('tests there use the app here', async ({ office }) => {
  const { port, heard } = await shop(
    office,
    `import { test, expect } from 'everytest';
import { createHash } from 'node:crypto';
test('buys', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button').click();
  await expect(page.getByRole('button')).toHaveText('Bought');
});
test('gets all of a large answer', async ({ request }) => {
  const all = await Promise.all([1, 2, 3].map(async () => (await request.get('/large')).body()));
  const wanted = createHash('sha256').update(Buffer.alloc(5_000_000, 'lamp ')).digest('hex');
  expect(all.map(body => createHash('sha256').update(body).digest('hex'))).toEqual([wanted, wanted, wanted]);
});
`,
  );
  const local = await office.run(['check', '--no-session']);
  expect(local.exitCode, local.stdout + local.stderr).toBe(0);
  const heardLocally = heard().sort();
  expect(heardLocally).toContain('POST /buy 3000000');
  await office.here('rm heard.log');

  const { stdout, stderr, exitCode } = await office.run(HERE);
  expect(exitCode, stdout + stderr).toBe(0);
  expect(stdout).toContain('2 passed');
  expect(stderr).toContain(`reach [::1]:${port} through the connection`);
  expect(heard().sort()).toEqual(heardLocally);
  expect(await office.there('ls')).not.toContain('heard.log');
  // Nothing of it stays, here or there.
  for (const host of ['[::1]', '127.0.0.1']) {
    await expect(fetch(`http://${host}:${port}/`)).rejects.toThrow();
  }
});

/** Asks the app 40 times, while the connection is cut once. */
async function cutWhileAsking(office: Office, more: Record<string, string> = {}) {
  const { heard } = await shop(
    office,
    `import { test, expect } from 'everytest';
test('asks again and again', async ({ request }) => {
  for (let number = 1; number <= 40; number++) {
    await expect(async () => expect((await request.get('/' + number)).ok()).toBe(true)).toPass({ timeout: 20_000 });
    await new Promise(resolve => setTimeout(resolve, 100));
  }
});
`,
  );
  const running = office.run([...HERE, '--timeout', '60000'], more);
  await expect.poll(() => heard().length, { timeout: 60_000 }).toBeGreaterThan(10);
  await office.cut();
  const { stdout, stderr, exitCode } = await running;
  expect(exitCode, stdout + stderr).toBe(0);
  expect(stderr).toContain('Connected again');
  expect(new Set(heard().slice(1))).toEqual(new Set(Array.from({ length: 40 }, (_, index) => `GET /${index + 1} 0`)));
}

test('the app is there again after a lost connection', async ({ office }) => {
  await cutWhileAsking(office);
});

test('who waits for the port gets an answer, even one that comes before the word that it is open', async ({ office, host }) => {
  const way = `${office.project}/tools/way`;
  office.write({
    'tools/way': `#!/bin/sh\nssh -T -o BatchMode=yes ${host} "$1" | node "${office.project}/tools/late.mjs"\n`,
    // Holds that word back, as a busy machine may.
    'tools/late.mjs': `process.stdin.on('data', bytes => {
  const text = bytes.toString('latin1');
  const open = /^{"open":.*\\n/m.exec(text)?.[0] ?? '';
  if (open) setTimeout(() => process.stdout.write(open), 500);
  process.stdout.write(text.replace(open, ''), 'latin1');
});
`,
    'machines.yml': `office:\n  connection: { command: "${way}" }\n`,
    'everytest.lock': JSON.stringify({ programs: { [way]: { sha256: createHash('sha256').update(way).digest('hex') } } }),
  });
  await office.here('chmod +x tools/way');
  await cutWhileAsking(office, { CI: '1' });
});

test('a port that is in use there is not taken for the app', async ({ office }) => {
  const { port } = await shop(office, `import { test } from 'everytest';\ntest('never', () => {});\n`);
  const other = createServer().listen(port, '127.0.0.1');
  const { stderr, exitCode } = await office.run(HERE);
  other.close();
  expect(exitCode).not.toBe(0);
  expect(stderr).toContain(`port ${port} cannot be opened there`);
});

test('a config without a web server says what is missing', async ({ office }) => {
  const { stderr, exitCode } = await office.run(HERE);
  expect(exitCode).not.toBe(0);
  expect(stderr).toContain('reuseExistingServer: true');
});
