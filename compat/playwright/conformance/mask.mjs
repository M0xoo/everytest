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
// Only the last one says by its name what it is. Every way of typing has its own, or one would hide it for the others.
const SECRETS = {
  SHOP_FILL: 'hunter 2&!"ß',
  SHOP_SEQUENCE: 'sesame-open-1',
  SHOP_INSERT: 'swordfish-22',
  SHOP_KEYS: 'tr0ub4dor&3',
  SHOP_CUT: 'never-typed-44',
  SHOP_AFTER: 'too-late-555',
  SHOP_ASKED: 'in-the-address-66',
  SHOP_EXPECTED: 'only-expected-77',
  SHOP_PASSWORD: 'correct-horse',
};
const env = { ...process.env, ...SECRETS, NO_COLOR: '1', XDG_CACHE_HOME: at('cache') };
delete env.CI;

const FILES = {
  'playwright.config.ts': `import { defineConfig } from '@playwright/test';
    export default defineConfig({
      testMatch: process.env.SHOP_CASE === 'names' ? 'names.spec.ts' : process.env.SHOP_CASE ? 'broken.spec.ts' : 'a.spec.ts',
      globalSetup: process.env.SHOP_CASE === 'setup' ? './setup.ts' : undefined,
      use: { baseURL: 'http://127.0.0.1:4481', actionTimeout: 900, trace: 'on', video: 'on' },
      reporter: [['list'], ['json', { outputFile: 'report.json' }], ['junit', { outputFile: 'report.xml' }], ['blob', { outputFile: 'blob.zip' }], ['html', { open: 'never' }]],
      webServer: { command: 'node server.mjs', port: 4481, reuseExistingServer: false } });`,
  'server.mjs': `import { createServer } from 'node:http';
    createServer((request, response) => {
      const password = new URL(request.url, 'http://localhost').searchParams.get('password');
      response.setHeader('content-type', 'text/html; charset=utf-8').end(password ? '<h1>Wrong: ' + password + '</h1>'
        : '<input aria-label="Name"><input type="password" aria-label="Password">'
        + '<script>if (location.search) fetch(location.href.replace("4481", "1")).catch(() => { throw new Error("no answer from " + location.href); })</script>');
    }).listen(4481, '127.0.0.1');`,
  'a.spec.ts': `import { test, expect } from '@playwright/test';
import { writeFileSync } from 'node:fs';
const { SHOP_FILL: secret, SHOP_SEQUENCE, SHOP_INSERT, SHOP_KEYS, SHOP_CUT, SHOP_AFTER, SHOP_ASKED, SHOP_EXPECTED, SHOP_PASSWORD } = process.env as Record<string, string>;
const [key, pin] = ['7', '123'];
test('fills', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Name').fill('Ada');
  await page.getByLabel('Password').fill(secret);
  await page.getByLabel('Password').pressSequentially(SHOP_SEQUENCE);
  await page.keyboard.insertText(SHOP_INSERT);
  console.log('typed ' + secret + ' for ' + SHOP_PASSWORD);
  console.log([SHOP_SEQUENCE, SHOP_INSERT].join(' and '));
  await page.goto('/?password=' + encodeURIComponent(secret));
  await expect(page.getByRole('heading')).toHaveText(secret);
});
test('types', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Name').focus();
  await page.keyboard.type('Grace\\t' + SHOP_KEYS);
  await page.getByLabel('Password').press(key);
  await page.getByLabel('Name').press('x');
  await page.getByLabel('Password').fill(pin);
  await test.step('says ' + SHOP_KEYS, () => { throw new Error(SHOP_KEYS + ' is wrong'); });
});
test('is cut off', async ({ page }) => {
  test.setTimeout(1500);
  await page.goto('/');
  await page.getByLabel('Name').focus();
  await page.keyboard.type('Grace\\t' + SHOP_CUT, { delay: 400 });
});
test('asks', async ({ page }) => {
  const failed = page.waitForEvent('pageerror');
  await page.goto('/?page=2&token=' + SHOP_ASKED);
  await failed;
  await expect(page).toHaveURL('/?page=3&token=' + SHOP_ASKED, { timeout: 300 });
});
test('expects', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByLabel('Password')).toHaveValue(SHOP_EXPECTED, { timeout: 300 });
});
test('refuses ' + SHOP_PASSWORD, ({}, info) => writeFileSync(info.outputPath('note.txt'), info.snapshotPath?.() ?? ''));
test.afterAll(async ({ browser }) => {
  const page = await browser.newPage();
  await page.goto('http://127.0.0.1:4481/');
  await page.getByLabel('Pasword').fill(SHOP_AFTER, { timeout: 300 });
});
`,
  'setup.ts': `export default () => { throw new Error('cannot sign in with ' + process.env.SHOP_PASSWORD); };`,
  'broken.spec.ts': `import { test } from '@playwright/test';
test('is there', () => {});
if (process.env.SHOP_CASE === 'load') throw new Error('cannot load with ' + process.env.SHOP_PASSWORD);`,
  'names.spec.ts': `import { test } from '@playwright/test';
const typed = ['open', 'sesame'].join('');
test.describe('opensesame & more', () => {
  test('may read an opensesame', async ({ page }) => {
    await page.goto('/');
    await page.getByLabel('Password').fill(typed);
    console.log('typed ' + typed);
  });
  test('made of ' + typed, () => {});
});`,
};
for (const [name, content] of Object.entries(FILES)) writeFileSync(at(name), content);

const runIn = (more, ...options) => new Promise((resolve) => {
  execFile(binary, options, { cwd: directory, env: { ...env, ...more }, maxBuffer: 1 << 28 }, (error, stdout, stderr) => resolve(stdout + stderr));
});

const run = (...options) => runIn({}, ...options);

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

/** The names of all files, and what leaks into them. */
function search() {
  const files = [...written(directory)];
  return { names: files.map(([name]) => name), found: files.flatMap(([name, content]) => [...leaks('a name', name), ...leaks(name, content.toString('utf8'))]) };
}

try {
  const told = { list: await run('check'), watch: await run('check', '--watch'), json: await run('check', '--reporter=json') };
  told.agent = await askAsAgent();
  await run('check');
  const { names, found } = search();
  const files = Object.fromEntries(['.everytest/last-run.json', 'report.json', 'report.xml', 'playwright-report/index.html'].map((name) => {
    assert(names.includes(name), `${name} is not in ${names.join(', ')}`);
    return [name, readFileSync(at(name), 'utf8')];
  }));
  assert(names.some((name) => name.endsWith('events.jsonl')), names.join(', '));
  told.setup = await runIn({ SHOP_CASE: 'setup' }, 'check');
  told.load = await runIn({ SHOP_CASE: 'load' }, 'check');
  // The kept test writes its trace again when another run lets go of it.
  told.kept = await run('check', '--continue=always', '--grep=fills');
  told.other = await run('check', '--grep=refuses');
  found.push(...search().found, ...Object.entries(told).flatMap(([name, text]) => leaks(name, text)));
  assert.deepEqual(found, []);

  // All of it is there, and says what it does not show.
  for (const [name, text] of Object.entries({ ...told, ...files })) assert.match(text, /•••/, name);
  assert(names.includes('blob.zip/report.jsonl'), names.join(', '));
  if (!byNode) assert(names.some((name) => /playwright-report.data.*\.zip.test\.trace$/.test(name)), names.join(', '));
  JSON.parse(files['report.json']);
  const last = files['.everytest/last-run.json'];
  for (const title of ["fill('Ada')", "press('x')", "fill('•••')", "press('•••')", 'token=•••']) assert(last.includes(title), `${title} is not in ${last}`);

  // A name that stands in its file is told with what is a secret elsewhere.
  const named = { list: await runIn({ SHOP_CASE: 'names' }, 'check') };
  for (const name of ['.everytest/last-run.json', 'report.json', 'report.xml']) named[name] = readFileSync(at(name), 'utf8');
  for (const [name, content] of written(directory)) if (name === 'blob.zip/report.jsonl') named[name] = content.toString('utf8');
  for (const [name, text] of Object.entries(named)) {
    for (const title of [/opensesame (?:&|&amp;) more/, /may read an opensesame/, /made of •••/]) assert.match(text, title, name);
    assert.doesNotMatch(text, /made of opensesame|typed opensesame|fill\('opensesame/, name);
  }
  console.log(`mask.mjs: nothing leaks into ${names.length} files`);
} finally {
  await run('stop');
  rmSync(directory, { recursive: true, maxRetries: 5 });
}
