// Talks to `everytest mcp` as a coding agent does, and checks what it answers.
// usage: node mcp.mjs <everytest binary> [part of a title]
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';

const binary = resolve(process.argv[2]);

const FILES = {
  'playwright.config.ts': `import { defineConfig } from '@playwright/test';
    const port = 4400 + Number(process.env.CASE);
    export default defineConfig({ use: { baseURL: \`http://127.0.0.1:\${port}\` }, reporter: 'json',
      projects: [{ name: 'setup', testMatch: /prepare\\.ts/ }, { name: 'main', dependencies: ['setup'], grep: /@main/ }],
      webServer: { command: \`node server.mjs \${port}\`, port, reuseExistingServer: false } });`,
  'server.mjs': `import { createServer } from 'node:http';
    createServer((request, response) => response.setHeader('content-type', 'text/html').end(
      request.url === '/second' ? '<title>Two</title><h1>Second</h1>' : \`<title>One</title><h1>First</h1>
        <button onclick="total.textContent = Number(total.textContent) + 1">Add</button><p id="total">0</p>
        <a href="/second">Next</a><a href="/second" target="_blank">Window</a>\`)).listen(Number(process.argv[2]), '127.0.0.1');
    // The next run may not start while this one still has the port.
    process.on('SIGTERM', () => setTimeout(() => process.exit(), 500));`,
  'prepare.ts': `import { test } from '@playwright/test'; test('prepares', () => console.log('prepared'));`,
  'fixtures.ts': `import { test as base } from '@playwright/test';
    export const test = base.extend<{ word: string }>({ word: async ({}, use) => use('right') });`,
  'a.spec.ts': `import { test, expect } from '@playwright/test';
test('passes @main', async ({ page }) => { await page.goto('/'); await expect(page.locator('h1')).toHaveText('First'); });
test('fails @main', async ({ page }) => { await page.goto('/'); expect(await page.title()).toBe('Other'); });
`,
};

function project(number) {
  const directory = realpathSync(mkdtempSync('/tmp/everytest-'));
  for (const [name, text] of Object.entries(FILES)) writeFileSync(join(directory, name), text);
  const cache = join(directory, 'cache');
  const env = { ...process.env, NO_COLOR: '1', CASE: String(number), XDG_CACHE_HOME: cache };
  delete env.CI;
  const server = spawn(binary, ['mcp'], { cwd: directory, env, stdio: ['pipe', 'pipe', 'inherit'] });
  const waiting = new Map();
  const progress = [];
  let last = 0;
  createInterface({ input: server.stdout }).on('line', (line) => {
    // Anything else on stdout would break a client.
    const message = JSON.parse(line);
    if (message.method === 'notifications/progress') progress.push(message.params);
    waiting.get(message.id)?.(message);
  });
  const send = (message) => server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
  const ask = (method, params) => {
    const id = ++last;
    send({ id, method, params });
    return new Promise((done) => waiting.set(id, done));
  };
  return {
    directory,
    progress,
    ask,
    send,
    /** Greets the server the way clients did before 2026-07-28. */
    async greet() {
      const clientInfo = { name: 'check', version: '1' };
      const { result } = await ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo });
      send({ method: 'notifications/initialized' });
      return result;
    },
    async call(name, args = {}, _meta = undefined) {
      const { result, error } = await ask('tools/call', { name, arguments: args, _meta });
      assert(result, JSON.stringify(error));
      return { text: result.content[0].text, isError: result.isError === true };
    },
    steps() {
      return readdirSync(join(directory, '.everytest')).filter((name) => name.startsWith('steps-'));
    },
    async remove() {
      const gone = new Promise((done) => server.on('exit', done));
      server.stdin.end();
      await gone;
      execFileSync(binary, ['stop'], { cwd: directory, env });
      rmSync(directory, { recursive: true });
    },
  };
}

const CASES = {
  'clients of both generations find the tools': async ({ greet, ask }) => {
    assert.equal((await greet()).serverInfo.name, 'everytest');
    const { result } = await ask('tools/list', {});
    assert.deepEqual(result.tools.map((tool) => tool.name).sort(), ['list_tests', 'read_docs', 'run_tests', 'try_steps']);
  },
  'a client that does not say hello': async ({ ask }) => {
    const _meta = {
      'io.modelcontextprotocol/protocolVersion': '2026-07-28',
      'io.modelcontextprotocol/clientCapabilities': {},
      'io.modelcontextprotocol/clientInfo': { name: 'check', version: '1' },
    };
    const { result: found } = await ask('server/discover', { _meta });
    assert(found.supportedVersions.includes('2026-07-28'));
    const { result } = await ask('tools/call', { name: 'list_tests', arguments: {}, _meta });
    assert.match(result.content[0].text, /3 tests/);
  },
  'running tests': async ({ greet, call, progress }) => {
    await greet();
    const all = await call('run_tests', {}, { progressToken: 'all' });
    assert.match(all.text, /expect\(received\)\.toBe[\s\S]*a\.spec\.ts:3[\s\S]*The page then:[\s\S]*1 failed[\s\S]*2 passed/);
    assert.equal(all.isError, false);
    assert(progress.length > 0 && progress.every(({ progressToken }) => progressToken === 'all'));
    const one = await call('run_tests', { tests: ['a.spec.ts:2'] });
    assert.match(one.text, /2 passed/);
    const none = await call('run_tests', { grep: 'nothing like it' });
    assert.match(none.text, /no tests found/);
    assert(none.isError);
  },
  'steps go on from the ones before': async ({ greet, call, steps }) => {
    await greet();
    const first = await call('try_steps', { code: "await page.goto('/'); console.log('title', await page.title());" });
    assert.match(first.text, /prepared[\s\S]*title One[\s\S]*Started from the beginning[\s\S]*✓ done[\s\S]*The page now: http\S+ "One"/);
    await call('try_steps', { code: "await page.getByRole('button').click();" });
    const wrong = await call('try_steps', { code: "await page.getByRole('button').click();\nawait page.getByText('Nxt').click({ timeout: 300 });" });
    assert.match(wrong.text, /✗ stopped[\s\S]*Nxt[\s\S]*The page now/);
    const broken = await call('try_steps', { code: 'await page.click(' });
    assert.match(broken.text, /✗ stopped/);
    await call('list_tests');
    const now = await call('try_steps', { code: '' });
    assert.doesNotMatch(now.text, /Started/);
    assert.match(now.text, /✓ done[\s\S]*The page now: http\S+ "One"[\s\S]*2/);
    assert.deepEqual(steps(), []);
  },
  'a handler from earlier steps still works': async ({ greet, call }) => {
    await greet();
    await call('try_steps', { code: "await page.route('**/second', (route) => route.fulfill({ body: 'made up', contentType: 'text/html' }));" });
    const next = await call('try_steps', { code: "await page.goto('/second'); console.log(await page.locator('body').textContent());" });
    assert.match(next.text, /made up/);
  },
  'other windows and other fixtures': async ({ greet, call }) => {
    await greet();
    await call('try_steps', { code: "await page.goto('/'); await page.getByText('Window').click();" });
    const window = await call('try_steps', { code: "const [, two] = page.context().pages(); await two.waitForLoadState(); console.log(await two.title());" });
    assert.match(window.text, /Two/);
    const program = await call('try_steps', { fixtures: ['page', 'terminal'], code: "await terminal.run('sh'); await terminal.submit('echo $((20 + 22))'); await expect(terminal.getByText('42')).toBeVisible();" });
    assert.match(program.text, /✓ done[\s\S]*The terminal then[\s\S]*42/, program.text);
    const again = await call('try_steps', { code: "await terminal.submit('echo $((50 + 5))'); await expect(terminal.getByText('55')).toBeVisible();" });
    assert.match(again.text, /✓ done[\s\S]*55/, again.text);
    assert.equal(again.text.split('The terminal then').length, 2);
  },
  'fixtures of the project': async ({ greet, call }) => {
    await greet();
    const own = await call('try_steps', { test_from: 'fixtures.ts', fixtures: ['word'], code: 'console.log(word); expect(word).toBe("right");' });
    assert.match(own.text, /right[\s\S]*✓ done/, own.text);
  },
  'starting over': async ({ greet, call }) => {
    await greet();
    await call('try_steps', { code: "await page.goto('/second');" });
    const fresh = await call('try_steps', { start_over: true, code: 'console.log(page.url());' });
    assert.match(fresh.text, /about:blank[\s\S]*Started/);
    await call('run_tests', { tests: ['a.spec.ts:2'] });
    const after = await call('try_steps', { code: "await page.goto('/');" });
    assert.match(after.text, /Started[\s\S]*✓ done/);
  },
  'cancelling': async ({ greet, call, ask, send }) => {
    await greet();
    ask('tools/call', { name: 'try_steps', arguments: { code: 'await page.waitForTimeout(25_000);' } });
    await new Promise((done) => setTimeout(done, 1500));
    send({ method: 'notifications/cancelled', params: { requestId: 2 } });
    const started = Date.now();
    const after = await call('try_steps', { code: "await page.goto('/');" });
    assert.match(after.text, /✓ done/, after.text);
    assert(Date.now() - started < 15_000);
  },
  'the docs': async ({ greet, call }) => {
    await greet();
    assert.match((await call('read_docs', { page: 'terminal' })).text, /terminal\.run[\s\S]*- `submit` \(act\)/);
    const missing = await call('read_docs', { page: 'nothing' });
    assert(missing.isError && missing.text.includes('getting-started'));
  },
};

const chosen = Object.entries(CASES).filter(([title]) => title.includes(process.argv[3] ?? ''));
const outcomes = await Promise.all(chosen.map(async ([title, check], number) => {
  const place = project(number);
  try {
    await check(place);
    return `✓ ${title}`;
  } catch (error) {
    process.exitCode = 1;
    return `✗ ${title}\n${error.message}\n`;
  } finally {
    await place.remove();
  }
}));
console.log(outcomes.join('\n'));
