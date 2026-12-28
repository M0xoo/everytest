// Fails a test, fixes it or its app, and checks what the next run does again and what it does not.
// usage: node carry-on.mjs <everytest binary> [part of a title]   (EVERYTEST_RUNTIME=node has Node run the tests)
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const binary = resolve(process.argv[2]);
const env = { ...process.env, NO_COLOR: '1' };
delete env.CI;

const FILES = {
  'playwright.config.ts': `import { defineConfig } from '@playwright/test';
    const port = 4300 + Number(process.env.CASE);
    export default defineConfig({ timeout: 6_000, expect: { timeout: 700 }, use: { baseURL: \`http://127.0.0.1:\${port}\` },
      webServer: { command: \`node server.mjs \${port}\`, port, reuseExistingServer: false } });`,
  // Every request leaves a line in the log, which is how a case knows what was done again.
  'server.mjs': `import { createServer } from 'node:http'; import { appendFileSync, readFileSync } from 'node:fs';
    createServer((request, response) => {
      appendFileSync('log', request.method + ' ' + request.url + '\\n');
      if (request.url === '/api') return response.end('made');
      response.setHeader('content-type', 'text/html').end(readFileSync(request.url === '/second' ? 'second.html' : 'first.html'));
    }).listen(Number(process.argv[2]), '127.0.0.1');`,
  'first.html': '<h1>First</h1><input id="name"><a href="/second">Next</a>',
  'second.html': '<h1>Second</h1><button onclick="total.textContent = Number(total.textContent) + 1">Add</button><p id="total">0</p><p id="end">wrong</p>',
  'helper.ts': 'export const word = "right";',
  'a.spec.ts': `import { test, expect } from '@playwright/test';
import { appendFileSync } from 'node:fs';
import { word } from './helper';
const started = Date.now();
test.beforeEach(() => appendFileSync('log', 'beforeEach\\n'));
test.afterEach(() => appendFileSync('log', 'afterEach\\n'));
test('buys', async ({ page, baseURL }) => {
  await fetch(baseURL + '/api', { method: 'POST', body: JSON.stringify({ id: Math.random(), started, uuid: crypto.randomUUID(), at: new Date() }) });
  await page.goto('/');
  await page.locator('#name').fill('user ' + Date.now() + Math.random());
  await page.waitForTimeout(1100);
  expect(page.url()).toMatch(/\\d\\/$/);
  await page.getByRole('link').click();
  await page.getByRole('button').click();
  await expect(page.locator('#total')).toHaveText('1');
  await expect(page.locator('#end')).toHaveText(word);
});
`,
};

function project(number) {
  const directory = realpathSync(mkdtempSync('/tmp/everytest-'));
  const at = (name) => join(directory, name);
  const cache = at('cache');
  const command = (args) => new Promise((resolve) => {
    const options = { cwd: directory, env: { ...env, CASE: String(number), XDG_CACHE_HOME: cache } };
    execFile(binary, args, options, (error, stdout, stderr) => resolve({ output: stdout + stderr, passed: !error }));
  });
  for (const [name, text] of Object.entries(FILES)) writeFileSync(at(name), text);
  return {
    edit(name, from, to) {
      const text = readFileSync(at(name), 'utf8');
      assert(text.includes(from), `${name} has no ${from}`);
      writeFileSync(at(name), text.replace(from, () => to));
    },
    /** Runs the test and answers what it printed and what the server and the hooks saw meanwhile. */
    async run(...options) {
      writeFileSync(at('log'), '');
      const { output, passed } = await command(['check', ...options]);
      return { output, passed, log: readFileSync(at('log'), 'utf8').trim().split('\n').filter((line) => line !== 'GET /favicon.ico') };
    },
    stop: () => command(['stop']),
    log: () => readFileSync(at('log'), 'utf8'),
    remove: () => rmSync(directory, { recursive: true }),
  };
}

const WHOLE_RUN = ['beforeEach', 'POST /api', 'GET /', 'GET /second', 'afterEach'];
const FAILED_RUN = WHOLE_RUN.slice(0, -1);
/** What a run saw after it let go of the kept test. */
const afterwards = ({ log }) => log.slice(log.indexOf('afterEach') + 1);
const before = ({ log }) => log.slice(0, log.indexOf('afterEach'));

const CASES = {
  'the test is fixed: only what is left runs, then everything once': async (project) => {
    const first = await project.run();
    assert.deepEqual(first.log, FAILED_RUN);
    assert.match(first.output, /carries on from there/);
    project.edit('a.spec.ts', 'toHaveText(word)', "toHaveText('wrong')");
    const second = await project.run();
    assert(second.passed, second.output);
    assert.match(second.output, /Carried on.*saved 1\.\ds/);
    assert.deepEqual(before(second), []);
    assert.deepEqual(afterwards(second).slice(-5), WHOLE_RUN);
  },
  'the app is fixed: its page loads again, and what came before does not': async (project) => {
    await project.run();
    project.edit('second.html', 'wrong', 'right');
    const second = await project.run('--continue', 'auto');
    assert(second.passed, second.output);
    assert.match(second.output, /Carried on/);
    assert.deepEqual(before(second), ['GET /second']);
  },
  'the app is fixed, and remembers what the test did': async (project) => {
    project.edit('second.html', 'onclick="total.textContent = Number(total.textContent) + 1"', 'onclick="total.textContent = localStorage.n = Number(localStorage.n ?? 0) + 1"');
    await project.run();
    project.edit('second.html', 'wrong', 'right');
    const second = await project.run();
    assert(second.passed, second.output);
    assert.match(second.output, /Carried on/);
  },
  'it stops again further on, twice': async (project) => {
    project.edit('a.spec.ts', "'1');\n", "'2');\n  await page.getByRole('button').click();\n");
    await project.run();
    project.edit('a.spec.ts', "'2')", "'1')");
    const second = await project.run();
    assert(!second.passed);
    assert.match(second.output, /Carried on[^]*✗ expect[^]*#end[^]*carries on from there/);
    assert.deepEqual(second.log, ['']);
    project.edit('second.html', 'wrong', 'right');
    const third = await project.run();
    assert(third.passed, third.output);
    assert.deepEqual(before(third), ['GET /second']);
  },
  'nothing is fixed: it starts over, and fails': async (project) => {
    await project.run();
    const second = await project.run();
    assert(!second.passed);
    assert.match(second.output, /Starting over: it stops at the same step\.[^]*carries on from there/);
    assert.deepEqual(afterwards(second).slice(-4), FAILED_RUN);
  },
  'an earlier step is changed: it starts over': async (project) => {
    await project.run();
    project.edit('a.spec.ts', "fill('user '", "fill('person '");
    assert.match((await project.run()).output, /Starting over: the test changed before the step it stopped at/);
  },
  'a helper is changed: it starts over': async (project) => {
    await project.run();
    project.edit('helper.ts', 'right', 'wrong');
    const second = await project.run();
    assert(second.passed, second.output);
    assert.match(second.output, /Starting over: helper\.ts changed too/);
  },
  'a hook is changed: it starts over': async (project) => {
    await project.run();
    project.edit('a.spec.ts', "'beforeEach", "'before each");
    assert.match((await project.run()).output, /Starting over: more than the test itself changed/);
  },
  'responses it waited for are remembered': async (project) => {
    const click = "await page.getByRole('link').click();";
    project.edit('a.spec.ts', click, `const waiting = page.waitForResponse('/second');\n  ${click}\n  expect(await (await waiting).text()).toContain('Second');`);
    await project.run();
    project.edit('a.spec.ts', 'toHaveText(word)', "toHaveText('wrong')");
    const second = await project.run();
    assert(second.passed, second.output);
    assert.match(second.output, /Carried on/);
    assert.deepEqual(before(second), []);
  },
  'a test that listens to its page is not kept': async (project) => {
    project.edit('a.spec.ts', "  await page.goto('/');", "  page.on('console', () => {});\n  await page.goto('/');");
    const { output, log } = await project.run();
    assert.doesNotMatch(output, /carries on/);
    assert.equal(log.at(-1), 'afterEach');
  },
  'a failure shows the page': async (project) => {
    const { output } = await project.run();
    assert.match(output, /The page then: http:\/\/\S+\n {6}\S/);
  },
  'stopping cleans up': async (project) => {
    await project.run();
    assert(!project.log().includes('afterEach'));
    await project.stop();
    assert(project.log().includes('afterEach'));
  },
  'it can be turned off': async (project) => {
    const first = await project.run('--continue', 'never');
    assert.doesNotMatch(first.output, /carries on/);
    assert.deepEqual(first.log.at(-1), 'afterEach');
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
    await place.stop();
    place.remove();
  }
}));
console.log(outcomes.join('\n'));
