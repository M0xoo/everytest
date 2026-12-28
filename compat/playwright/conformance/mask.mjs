// Runs tests that type passwords, and searches everything that is told and written for them.
// usage: node mask.mjs <everytest binary>   (EVERYTEST_RUNTIME=node has Node run the tests)
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { inflateRawSync } from 'node:zlib';

const binary = resolve(process.argv[2]);
const byNode = process.env.EVERYTEST_RUNTIME === 'node';
const directory = realpathSync(mkdtempSync('/tmp/everytest-'));
const at = (name) => join(directory, name);
// Only the second one says by its name what it is.
const SECRETS = { SHOP_ENTRY: 'hunter 2&!"ß', SHOP_PASSWORD: 'correct-horse' };
const env = { ...process.env, ...SECRETS, NO_COLOR: '1', XDG_CACHE_HOME: at('cache') };
delete env.CI;

const FILES = {
  'playwright.config.ts': `import { defineConfig } from '@playwright/test';
    export default defineConfig({
      use: { baseURL: 'http://127.0.0.1:4481', actionTimeout: 900, trace: 'on' },
      reporter: [['list'], ['json', { outputFile: 'report.json' }], ['junit', { outputFile: 'report.xml' }]],
      webServer: { command: 'node server.mjs', port: 4481, reuseExistingServer: false } });`,
  'server.mjs': `import { createServer } from 'node:http';
    createServer((request, response) => {
      const password = new URL(request.url, 'http://localhost').searchParams.get('password');
      response.setHeader('content-type', 'text/html; charset=utf-8').end(password ? '<h1>Wrong: ' + password + '</h1>'
        : '<input aria-label="Name"><input type="password" aria-label="Password">');
    }).listen(4481, '127.0.0.1');`,
  'a.spec.ts': `import { test, expect } from '@playwright/test';
const secret = process.env.SHOP_ENTRY!;
const [key, pin] = ['7', '123'];
test('fills', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Name').fill('Ada');
  await page.getByLabel('Password').fill(secret);
  await page.getByLabel('Password').pressSequentially(secret);
  await page.keyboard.insertText(secret);
  console.log('typed ' + secret + ' for ' + process.env.SHOP_PASSWORD);
  await page.goto('/?password=' + encodeURIComponent(secret));
  await expect(page.getByRole('heading')).toHaveText(secret);
});
test('types', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Name').focus();
  await page.keyboard.type('Grace\\t' + secret);
  await page.getByLabel('Password').press(key);
  await page.getByLabel('Name').press('x');
  await page.getByLabel('Password').fill(pin);
  await test.step('says ' + secret, () => { throw new Error(secret + ' is wrong'); });
});
`,
};
for (const [name, content] of Object.entries(FILES)) writeFileSync(at(name), content);

const run = (...options) => new Promise((resolve) => {
  execFile(binary, options, { cwd: directory, env, maxBuffer: 1 << 28 }, (error, stdout, stderr) => resolve(stdout + stderr));
});

/** What a coding agent is told. */
async function askAsAgent() {
  const server = spawn(binary, ['mcp'], { cwd: directory, env, stdio: ['pipe', 'pipe', 'inherit'] });
  const send = (message) => server.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
  const clientInfo = { name: 'check', version: '1' };
  send({ id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo } });
  send({ method: 'notifications/initialized' });
  send({ id: 2, method: 'tools/call', params: { name: 'run_tests', arguments: {} } });
  try {
    for await (const line of createInterface({ input: server.stdout })) {
      const { id, result, error } = JSON.parse(line);
      if (id === 2) return result?.content[0].text ?? assert.fail(JSON.stringify(error));
    }
    return assert.fail('the MCP server ended');
  } finally {
    server.stdin.end();
  }
}

/** The files of a folder and of the archives in it. */
function* written(folder) {
  for (const entry of readdirSync(folder, { withFileTypes: true, recursive: true })) {
    if (!entry.isFile()) continue;
    const path = join(entry.parentPath, entry.name);
    const [name, content] = [relative(directory, path), readFileSync(path)];
    yield [name, content];
    if (!name.endsWith('.zip')) continue;
    for (let start = 0; content.readUInt32LE(start) === 0x04034b50;) {
      const [packed, nameLength, extra] = [content.readUInt32LE(start + 18), content.readUInt16LE(start + 26), content.readUInt16LE(start + 28)];
      const body = start + 30 + nameLength + extra;
      yield [`${name}/${content.toString('utf8', start + 30, start + 30 + nameLength)}`, inflateRawSync(content.subarray(body, body + packed))];
      start = body + packed;
    }
  }
}

const spellings = Object.values(SECRETS).flatMap((secret) => [
  secret, JSON.stringify(secret).slice(1, -1), encodeURIComponent(secret), encodeURI(secret), new URLSearchParams({ '': secret }).toString().slice(1),
  secret.replace('&', '&amp;'),
]);
// The parts of titles that are too short to be hidden anywhere else.
const titles = /(?:press|fill)\('(?:7|123)'\)/;
const leaks = (name, text) => text.split('\n').filter((line) => titles.test(line) || spellings.some((spelled) => line.includes(spelled)))
  .map((line) => `${name}: ${line.slice(0, 300)}`);

try {
  const told = { list: await run('check'), watch: await run('check', '--watch'), json: await run('check', '--reporter=json') };
  told.agent = await askAsAgent();
  const found = Object.entries(told).flatMap(([name, text]) => leaks(name, text));
  const names = [];
  for (const [name, content] of written(directory)) {
    names.push(name);
    found.push(...leaks(name, content.toString('utf8')));
  }
  assert.deepEqual(found, []);

  // All of it is there, and says what it does not show.
  for (const name of ['.everytest/last-run.json', 'report.json', 'report.xml']) {
    assert(names.includes(name), `${name} is not in ${names.join(', ')}`);
    assert.match(readFileSync(at(name), 'utf8'), /•••/, name);
  }
  if (!byNode) assert(names.some((name) => name.endsWith('.zip/test.trace')), names.join(', '));
  for (const [name, text] of Object.entries(told)) assert.match(text, /•••/, name);
  JSON.parse(readFileSync(at('report.json'), 'utf8'));
  const last = readFileSync(at('.everytest/last-run.json'), 'utf8');
  for (const title of ["fill('Ada')", "press('x')", "fill('•••')", "press('•••')"]) assert(last.includes(title), `${title} is not in ${last}`);
  console.log(`mask.mjs: nothing leaks into ${names.length} files`);
} finally {
  await run('stop');
  rmSync(directory, { recursive: true, maxRetries: 5 });
}
