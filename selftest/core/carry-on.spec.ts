// Fails a test, fixes it or its app, and checks what the next run does again and what it does not.
import { spawn } from 'node:child_process';
import { utimesSync } from 'node:fs';
import { join } from 'node:path';
import { everytest, expect, freePort, Project, quoted, test as base } from '../project';

const SPEC = `import { test, expect } from '@playwright/test';
import { appendFileSync } from 'node:fs';
import { word } from './helper';
const started = Date.now();
test.beforeEach(() => appendFileSync('.log', 'beforeEach\\n'));
test.afterEach(() => appendFileSync('.log', 'afterEach\\n'));
test('buys', async ({ page, request }) => {
  await request.post('/api', { data: { id: Math.random(), started, uuid: crypto.randomUUID(), at: new Date() } });
  await page.goto('/');
  await page.locator('#name').fill('user ' + Date.now() + Math.random());
  await page.waitForTimeout(1100);
  expect(page.url()).toMatch(/\\d\\/$/);
  await page.getByRole('link').click();
  await page.getByRole('button').click();
  await expect(page.locator('#total')).toHaveText('1');
  await expect(page.locator('#end')).toHaveText(word, { timeout: 700 });
});
`;

const files = (port: number) => ({
  'playwright.config.ts': `import { defineConfig } from '@playwright/test';
    export default defineConfig({ timeout: 40_000, expect: { timeout: 10_000 }, use: { baseURL: 'http://127.0.0.1:${port}' },
      webServer: { command: 'node server.mjs', port: ${port}, reuseExistingServer: false } });`,
  // Every request leaves a line in the log, which is how a test knows what was done again.
  'server.mjs': `import { createServer } from 'node:http'; import { appendFileSync, readFileSync } from 'node:fs';
    createServer((request, response) => {
      if (request.url !== '/favicon.ico') appendFileSync('.log', request.method + ' ' + request.url + '\\n');
      if (request.url === '/api') return response.end('made');
      response.setHeader('content-type', 'text/html').end(readFileSync(request.url === '/second' ? 'second.html' : 'first.html'));
    }).listen(${port}, '127.0.0.1');`,
  'first.html': '<h1>First</h1><input id="name"><a href="/second">Next</a>',
  'second.html':
    '<h1>Second</h1><button onclick="total.textContent = Number(total.textContent) + 1">Add</button><p id="total">0</p><p id="end">wrong</p>',
  'helper.ts': 'export const word = "right";',
  'a.spec.ts': SPEC,
});

const WHOLE_RUN = ['beforeEach', 'POST /api', 'GET /', 'GET /second', 'afterEach'];
const FAILED_RUN = WHOLE_RUN.slice(0, -1);

class Shop {
  constructor(private project: Project) {}

  edit(name: string, from: string, to: string) {
    this.project.edit(name, from, to);
  }

  /** Runs the test and answers what it printed and what the server and the hooks saw meanwhile. */
  async run(...given: string[]) {
    this.project.write({ '.log': '' });
    const { said, exitCode } = await this.project.checkAgain(...given);
    const log = this.log();
    const end = log.indexOf('afterEach');
    // A run lets go of the kept test after it carried on, and before it runs everything once.
    return { said, exitCode, log, carriedOn: log.slice(0, end), afterwards: log.slice(end + 1) };
  }

  /** Gives a file a time long ago, as a copy or an archive may have. */
  age(name: string) {
    utimesSync(this.project.at(name), 1, 1);
  }

  /** Has the server read its pages only once, and say so. */
  readOnce() {
    this.edit('server.mjs', 'createServer((request', "const pages = { '/second': readFileSync('second.html') };\n    createServer((request");
    this.edit('server.mjs', "readFileSync(request.url === '/second' ? 'second.html' : 'first.html')", "pages[request.url] ?? readFileSync('first.html')");
    this.edit('server.mjs', "'127.0.0.1')", "'127.0.0.1', () => appendFileSync('.log', 'start\\n'))");
  }

  log() {
    return this.project.read('.log').split('\n').filter(Boolean);
  }}

const test = base.extend<{ runtime: string; shop: Shop }>({
  runtime: ['', { option: true }],
  shop: async ({ project, runtime }, use) => {
    project.write(files(await freePort()));
    if (runtime) project.env.EVERYTEST_RUNTIME = runtime;
    await use(new Shop(project));
  },
});

for (const runtime of ['', 'node']) {
  test.describe(runtime ? 'in Node' : 'in Rust', () => {
    test.use({ runtime });

    test('the test is fixed: only what is left runs, then everything once', async ({ shop }) => {
      const first = await shop.run();
      expect(first.exitCode).toBe(1);
      expect(first.log).toEqual(FAILED_RUN);
      expect(first.said).toContain('It waits where it stopped');
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('wrong',");
      const second = await shop.run();
      expect(second.said).toContain('Carried on from where the test stopped:\n');
      expect(second.carriedOn).toEqual([]);
      expect(second.afterwards).toEqual(WHOLE_RUN);
      expect(second.exitCode).toBe(0);
    });

    test('the app is fixed: its page loads again, and what came before does not', async ({ shop }) => {
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run('--continue', 'auto');
      expect(second.said).toContain('Carried on');
      expect(second.carriedOn).toEqual(['GET /second']);
      expect(second.exitCode).toBe(0);
    });

    test('the app is fixed, and remembers what the test did', async ({ shop }) => {
      const count = 'total.textContent = Number(total.textContent) + 1';
      shop.edit('second.html', count, 'total.textContent = localStorage.n = Number(localStorage.n ?? 0) + 1');
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run();
      expect(second.said).toContain('Carried on');
      expect(second.exitCode).toBe(0);
    });

    test('the test and the app are fixed: the page loads again', async ({ shop }) => {
      await shop.run();
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('fine',");
      shop.edit('second.html', 'wrong', 'fine');
      const second = await shop.run();
      expect(second.said).toMatch(/Carried on with the app as it is now, and \d steps? done again/);
      expect(second.carriedOn).toEqual(['GET /second']);
      expect(second.exitCode).toBe(0);
    });

    test('the test and the app are fixed, and the changed step passes on the old page', async ({ shop }) => {
      shop.edit('a.spec.ts', '{ timeout: 700 });\n', "{ timeout: 700 });\n  await expect(page.locator('h1')).toHaveText('Shop', { timeout: 700 });\n");
      await shop.run();
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('wrong',");
      shop.edit('second.html', 'Second', 'Shop');
      const second = await shop.run();
      expect(second.said).not.toContain('✗');
      expect(second.said).toMatch(/Carried on with the app as it is now, and \d steps? done again/);
      expect(second.carriedOn).toEqual(['GET /second']);
      expect(second.exitCode).toBe(0);
    });

    test('a step done twice makes a later one fail: it starts over and does not report it', async ({ shop }) => {
      const total = "  await expect(page.locator('#total')).toHaveText('1');\n";
      shop.edit('a.spec.ts', total, '');
      shop.edit('a.spec.ts', '{ timeout: 700 });\n', `{ timeout: 700 });\n${total.replace("'1'", "'1', { timeout: 700 }")}`);
      shop.edit('server.mjs', 'createServer((request', 'let count = 0;\n    createServer((request');
      shop.edit('server.mjs', "if (request.url === '/api')", "if (request.url === '/count') return response.end(String(++count));\n      if (request.url === '/api')");
      const count = 'total.textContent = Number(total.textContent) + 1';
      shop.edit('second.html', count, "fetch('/count').then((answer) => answer.text()).then((text) => (total.textContent = text))");
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run();
      expect(second.said).toMatch(/Starting over: it failed further on, but after \d steps? (was|were) done again, which can be the reason\./);
      expect(second.said).not.toContain('✗');
      expect(second.carriedOn).toEqual(['GET /second', 'GET /count']);
      expect(second.exitCode).toBe(0);
    });

    test('the app is fixed, and its server has to start again', async ({ shop }) => {
      shop.readOnce();
      expect((await shop.run()).log).toEqual(['start', ...FAILED_RUN]);
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run();
      expect(second.said).toMatch(/`node server\.mjs` is restarted[^]*Carried on with the app as it is now/);
      expect(second.carriedOn).toEqual(['GET /second', 'start', 'GET /second']);
      expect(second.afterwards).toEqual(['start', ...WHOLE_RUN]);
      expect(second.exitCode).toBe(0);
    });

    test('a slow page has its time after a restart too, and a file is changed whatever its time says', async ({ shop }) => {
      shop.readOnce();
      shop.edit('server.mjs', 'createServer((request, response) => {', "createServer(async (request, response) => {\n      if (request.url === '/second') await new Promise((done) => setTimeout(done, 900));");
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      shop.age('second.html');
      const second = await shop.run();
      expect(second.said).toMatch(/`node server\.mjs` is restarted[^]*Carried on with the app as it is now/);
      expect(second.exitCode).toBe(0);
    });

    test('only the test is changed, and not enough: the server goes on', async ({ shop }) => {
      shop.readOnce();
      await shop.run();
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('fine',");
      const second = await shop.run();
      expect(second.said).toContain('Starting over: it stopped at the same step again.');
      expect(second.carriedOn).toEqual(['GET /second']);
      expect(second.exitCode).toBe(1);
    });

    test('what the server writes itself is no change', async ({ shop }) => {
      shop.readOnce();
      const writes = "appendFileSync('visits.txt', request.url); if (request.url !== '/favicon.ico')";
      shop.edit('server.mjs', "if (request.url !== '/favicon.ico')", writes);
      shop.edit('server.mjs', 'const pages', "setInterval(() => appendFileSync('beats.txt', '.'), 50);\n    const pages");
      await shop.run();
      const second = await shop.run();
      expect(second.said).toContain('Starting over: it stopped at the same step again, and no file has changed since.');
      expect(second.carriedOn).toEqual(['GET /second']);
      expect(second.exitCode).toBe(1);
    });

    test('a server that forgets when it starts again: the test starts over', async ({ shop }) => {
      shop.readOnce();
      shop.edit('server.mjs', "if (request.url === '/api') return", "if (request.url === '/api') return (pages.isKnown = true) &&");
      shop.edit('server.mjs', 'pages[request.url] ??', '(pages.isKnown && pages[request.url]) ||');
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run();
      expect(second.said).toContain('Starting over: the server was restarted, and an earlier step failed when it was done again.');
      expect(second.carriedOn).toEqual(['GET /second', 'start', 'GET /second']);
      expect(second.afterwards).toEqual(['start', ...WHOLE_RUN]);
      expect(second.exitCode).toBe(0);
    });

    test('a server that gives the tests other variables when it starts again: the test starts over', async ({ shop }) => {
      shop.readOnce();
      shop.edit('playwright.config.ts', 'port:', "wait: { stdout: /key (?<shop_key>\\d+)/ }, name: 'shop ' +");
      // It writes its line first: who reads the key may end it at once.
      shop.edit('server.mjs', "'start\\n')", "'start\\n') || console.log('key ' + process.pid)");
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run();
      expect(second.said).toContain('Starting over: the server was restarted, and gives the tests other variables now.');
      expect(second.carriedOn).toEqual(['GET /second', 'start']);
      expect(second.afterwards).toEqual(['start', ...WHOLE_RUN]);
      expect(second.exitCode).toBe(0);
    });

    test('a server that somebody else started is left alone', async ({ project, shop }) => {
      shop.readOnce();
      shop.edit('playwright.config.ts', 'reuseExistingServer: false', 'reuseExistingServer: true');
      project.write({ '.log': '' });
      const server = spawn('node', ['server.mjs'], { cwd: project.directory, stdio: 'ignore' });
      try {
        await expect.poll(() => shop.log()).toEqual(['start']);
        await shop.run();
        shop.edit('second.html', 'wrong', 'right');
        const second = await shop.run();
        expect(second.said).toMatch(/was already running[^]*so it was not restarted[^]*Starting over: it stopped at the same step again\./);
        expect(second.carriedOn).toEqual(['GET /second']);
        expect(second.afterwards).toEqual(FAILED_RUN);
      } finally {
        server.kill();
      }
    });

    test('it stops again further on, twice', async ({ shop }) => {
      shop.edit('a.spec.ts', "'1');\n", "'2', { timeout: 700 });\n  await page.getByRole('button').click();\n");
      await shop.run();
      shop.edit('a.spec.ts', "'2', { timeout: 700 }", "'1'");
      const second = await shop.run();
      expect(second.exitCode).toBe(1);
      expect(second.said).toMatch(/Carried on[^]*✗ expect[^]*#end[^]*carries on from there/);
      expect(second.said).toContain('This was not a run from the start');
      expect(second.log).toEqual([]);
      shop.edit('second.html', 'wrong', 'right');
      const third = await shop.run();
      expect(third.carriedOn).toEqual(['GET /second']);
      expect(third.exitCode).toBe(0);
    });

    test('nothing is fixed: it starts over, and fails', async ({ shop }) => {
      await shop.run();
      const second = await shop.run();
      expect(second.exitCode).toBe(1);
      expect(second.said).toMatch(/Starting over: it stopped at the same step again, and no file has changed since\.[^]*carries on from there/);
      expect(second.afterwards).toEqual(FAILED_RUN);
    });

    test('an earlier step is changed: it starts over', async ({ shop }) => {
      await shop.run();
      shop.edit('a.spec.ts', "fill('user '", "fill('person '");
      const second = await shop.run();
      expect(second.said).toContain('Starting over: the test changed before the step it stopped at');
      expect(second.afterwards).toEqual(FAILED_RUN);
    });

    test('a helper is changed: it starts over', async ({ shop }) => {
      await shop.run();
      shop.edit('helper.ts', 'right', 'wrong');
      const second = await shop.run();
      expect(second.said).toContain('Starting over: helper.ts changed.');
      expect(second.afterwards).toEqual(WHOLE_RUN);
      expect(second.exitCode).toBe(0);
    });

    test('a hook is changed: it starts over', async ({ shop }) => {
      await shop.run();
      shop.edit('a.spec.ts', "'beforeEach", "'before each");
      const second = await shop.run();
      expect(second.said).toContain('Starting over: a.spec.ts changed outside of this test.');
      expect(second.afterwards).toEqual(['before each', ...FAILED_RUN.slice(1)]);
    });

    test('the command of the report carries on, however the test was chosen before', async ({ shop }) => {
      const first = await shop.run('--grep=buys');
      expect(first.said).toContain('this command carries on from there');
      const [, place] = first.said.match(/Run it again: everytest check (\S+)/)!;
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('wrong',");
      const second = await shop.run(place);
      expect(second.said).toContain('Carried on');
      expect(second.carriedOn).toEqual([]);
      expect(second.exitCode).toBe(0);
    });

    test('it carries on in another terminal window', async ({ project, shop }) => {
      project.env.TERM_SESSION_ID = 'one';
      await shop.run();
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('wrong',");
      project.env.TERM_SESSION_ID = 'two';
      expect((await shop.run()).said).toContain('Carried on');
    });

    test('with other options it does not carry on, and says so', async ({ shop }) => {
      await shop.run();
      const second = await shop.run('--timeout=30000');
      expect(second.said).toContain('Run it again: everytest check a.spec.ts:7 --timeout 30000\n');
      expect(second.said).toContain('This run is from the start, and a.spec.ts:7 no longer waits: ');
      expect(second.said).not.toContain('Carried on');
      expect(second.afterwards).toEqual(FAILED_RUN);
    });

    test('it can be run from the start instead', async ({ shop }) => {
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run('--continue=never');
      expect(second.said).not.toMatch(/Carried on|no longer waits/);
      expect(second.afterwards).toEqual(WHOLE_RUN);
      expect(second.exitCode).toBe(0);
    });

    test('it passes from there on, but not from the start', async ({ shop }) => {
      const answer = "response.end(existsSync('orders') ? 'made again' : (writeFileSync('orders', ''), 'made'))";
      shop.edit('server.mjs', "response.end('made')", answer);
      shop.edit('server.mjs', '{ appendFileSync,', '{ appendFileSync, existsSync, writeFileSync,');
      shop.edit('a.spec.ts', "await request.post('/api'", "const order = await request.post('/api'");
      shop.edit('a.spec.ts', "  await page.goto('/');", "  expect(await order.text()).toBe('made');\n  await page.goto('/');");
      await shop.run();
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('wrong',");
      const second = await shop.run();
      expect(second.said).toMatch(/Carried on[^]*which is the run that counts:[^]*1 failed[^]*The run from the start counts/);
      expect(second.exitCode).toBe(1);
    });

    test('it carries on with a trace, too', async ({ shop }) => {
      await shop.run('--trace=on');
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('wrong',");
      const second = await shop.run('--trace=on');
      expect(second.said).toContain('Carried on from where the test stopped:\n');
      expect(second.carriedOn).toEqual([]);
      expect(second.afterwards).toEqual(WHOLE_RUN);
      expect(second.exitCode).toBe(0);
    });

    test('responses it waited for are remembered', async ({ shop }) => {
      const click = "await page.getByRole('link').click();";
      const waits = `const waiting = page.waitForResponse('/second');\n  ${click}\n  expect(await (await waiting).text()).toContain('Second');`;
      shop.edit('a.spec.ts', click, waits);
      await shop.run();
      shop.edit('a.spec.ts', 'toHaveText(word,', "toHaveText('wrong',");
      const second = await shop.run();
      expect(second.said).toContain('Carried on');
      expect(second.carriedOn).toEqual([]);
      expect(second.exitCode).toBe(0);
    });

    test('a test that looks at what its page came with is not kept', async ({ shop }) => {
      shop.edit('a.spec.ts', "await page.goto('/');", "expect((await page.goto('/'))!.status()).toBe(200);");
      const { said, log } = await shop.run();
      expect(said).not.toContain('It waits where it stopped');
      expect(log).toEqual(WHOLE_RUN);
    });

    test('a test that listens to its page is not kept', async ({ shop }) => {
      shop.edit('a.spec.ts', "  await page.goto('/');", "  page.on('console', () => {});\n  await page.goto('/');");
      const { said, log } = await shop.run();
      expect(said).not.toContain('It waits where it stopped');
      expect(log).toEqual(WHOLE_RUN);
    });

    test('a failure shows the page', async ({ shop }) => {
      expect((await shop.run()).said).toMatch(/The page then: http:\/\/\S+\n {6}\S/);
    });

    test('stopping cleans up', async ({ project, shop }) => {
      await shop.run();
      expect(shop.log()).toEqual(FAILED_RUN);
      expect((await project.stop()).stdout).toContain('  stopped 1 session:\n');
      expect(shop.log()).toEqual(WHOLE_RUN);
    });

    test('the app is fixed, and the test uses two pages: it starts over and says why', async ({ shop }) => {
      shop.edit('a.spec.ts', "  await page.goto('/');", "  await (await page.context().newPage()).goto('/');\n  await page.goto('/');");
      await shop.run();
      shop.edit('second.html', 'wrong', 'right');
      const second = await shop.run();
      expect(second.said).toContain('Starting over: the test uses more than one page, and only one can be loaded again.');
      expect(second.exitCode).toBe(0);
    });

    test('the next run says that a test no longer waits', async ({ project, shop }) => {
      await shop.run();
      await project.stop();
      const told = 'This run is from the start, and a.spec.ts:7 no longer waits: its time is over, or its session has ended.';
      expect((await shop.run('a.spec.ts:7')).said).toContain(told);
      await project.stop();
      expect((await shop.run('--continue=never')).said).not.toContain('no longer waits');
      expect((await shop.run()).said).not.toContain('no longer waits');
    });

    test('it can be turned off', async ({ shop }) => {
      const first = await shop.run('--continue', 'never');
      expect(first.said).not.toContain('It waits where it stopped');
      expect(first.log).toEqual(WHOLE_RUN);
    });
  });
}

test('the line it was at has another test now', async ({ shop }) => {
  await shop.run('a.spec.ts:7');
  shop.edit('a.spec.ts', 'const started', '\nconst started');
  const { said, exitCode } = await shop.run('a.spec.ts:7');
  expect(said).toContain('no tests found at a.spec.ts:7. There are tests at a.spec.ts:8\n');
  expect(said).not.toContain('Starting over');
  expect(exitCode).toBe(1);
});

test('a run that finds its port taken names the test that may wait there', async ({ project, shop }) => {
  await shop.run();
  expect((await project.check()).stderr).toContain('`everytest stop --all` ends it');
});

test('two runs at once: the second says that it is one', async ({ project, shop }) => {
  project.write({ log: '' });
  const first = project.checkAgain();
  await expect.poll(() => shop.log(), { timeout: 20_000 }).toContain('GET /');
  expect((await project.checkAgain()).stderr).toContain('Another run is going on in this folder');
  expect((await first).stderr).not.toContain('Another run');
});

test('in CI nothing waits', async ({ project, shop }) => {
  project.env.CI = '1';
  const { said, log } = await shop.run('--continue', 'always');
  expect(said).not.toContain('It waits where it stopped');
  expect(log).toEqual(WHOLE_RUN);
  expect((await project.stop()).stdout).toBe('  no session\n');
});

test('with tests side by side, none waits, and the next run does them all', async ({ project, shop }) => {
  shop.edit('a.spec.ts', "test('buys'", "test('looks', async ({ page }) => { await page.goto('/second'); await page.waitForTimeout(1200); });\ntest('buys'");
  const first = await shop.run('--fully-parallel', '--workers=2');
  expect(first.said).toMatch(/1 failed, 1 passed/);
  expect(first.said).not.toContain('It waits where it stopped');
  expect(first.log.filter((line) => line === 'afterEach')).toHaveLength(2);
  shop.edit('second.html', 'wrong', 'right');
  const second = await shop.run('--fully-parallel', '--workers=2');
  expect(second.said).toContain('2 passed');
  expect(second.said).not.toContain('Carried on');
  expect(second.exitCode).toBe(0);
});

const STOPS = `import { test, expect } from '@playwright/test';
test('names it', async ({ page }) => {
  await page.goto('data:text/html,<p>One</p>');
  await test.step('gives it a name', async () => { await page.evaluate(() => { document.title = 'Two'; }); });
  await expect(page).toHaveTitle('Three', { timeout: 100 });
});
`;

test('a test of a program starts over when it did not change itself', async ({ project }) => {
  project.write({ 'a.spec.ts': `import { test, expect } from 'everytest';
test('says it', async ({ terminal }) => {
  await terminal.run('echo One');
  await expect(terminal.getByText('Two')).toBeVisible({ timeout: 100 });
});
` });
  expect((await project.checkAgain('--continue=always')).stdout).toContain('It waits where it stopped');
  expect((await project.checkAgain('--continue=always')).stdout)
    .toContain('Starting over: the test uses a terminal, an app or another plugin, and only a page can be loaded again.');
});

test('the command of the report carries on a test that is kept however soon it stops', async ({ project }) => {
  project.write({ 'a.spec.ts': STOPS });
  const { stdout } = await project.checkAgain('--continue=always');
  expect(stdout).toMatch(/Run it again: everytest check a\.spec\.ts:2 --continue always\n +It waits where it stopped, for ten minutes: this command/);
  project.edit('a.spec.ts', "'Three'", "'Two'");
  expect((await project.checkAgain('a.spec.ts:2', '--continue', 'always')).stdout).toContain('Carried on');
});

test('the command of the report has the other options of the run, as a shell needs them', async ({ project }) => {
  project.write({
    'a.spec.ts': STOPS,
    'my config.ts': `import { defineConfig } from '@playwright/test';
      export default defineConfig({ projects: [{ name: "Ada's phone" }, { name: 'desk' }] });`,
  });
  // A shell adds variables of its own, so both runs come from one.
  const check = (given: string) => project.run(`"${everytest}" check ${given}`);
  const { stdout } = await check(`-c "my config.ts" --grep=names --project="Ada's phone" -j1 -x --continue=always`);
  const [, options] = stdout.match(/Run it again: everytest check a\.spec\.ts:2 (.+)\n +It waits where it stopped, for ten minutes: this command/)!;
  expect(options).toBe(`--config ${quoted('my config.ts')} --project ${quoted("Ada's phone")} --workers 1 -x --continue always`);
  project.edit('a.spec.ts', "'Three'", "'Two'");
  const second = await check(`a.spec.ts:2 ${options}`);
  expect(second.stdout).toContain('Carried on');
  expect(second.exitCode).toBe(0);
});

test('the command of the report has the browser, and leaves out what chose the tests and their order', async ({ project }) => {
  project.write({ 'a.spec.ts': STOPS, 'chosen.txt': 'a.spec.ts › names it' });
  const { stdout } = await project.checkAgain(
    '--test-list=chosen.txt', '--shuffle=7', '--browser=chromium', '--trace=off', '--last-failed-file=last.json', '--continue=always',
  );
  const [, options] = stdout.match(/Run it again: everytest check a\.spec\.ts:2 (.+)\n +It waits where it stopped, for ten minutes: this command/)!;
  expect(options).toBe('--browser chromium --last-failed-file last.json --trace off --continue always');
  project.edit('a.spec.ts', "'Three'", "'Two'");
  expect((await project.checkAgain('a.spec.ts:2', ...options.split(' '))).stdout).toContain('Carried on');
});

test('the command for any failure has the config, the tsconfig and the project', async ({ project }) => {
  project.write({
    'own/a.spec.ts': STOPS,
    'own.config.ts': `import { defineConfig } from '@playwright/test';
      export default defineConfig({ testDir: 'own', projects: [{ name: 'small phone' }, { name: 'desk' }] });`,
    'own.json': '{}',
    'playwright.config.ts': "export default { testDir: 'others' };",
  });
  const { stdout } = await project.check('-c', 'own.config.ts', '--tsconfig=own.json', '--project=small phone', '--timeout=20000');
  const [, command] = stdout.match(/Run it again: everytest (.+)/)!;
  expect(command).toBe(`check ${join('own', 'a.spec.ts')}:2 --config own.config.ts --project ${quoted('small phone')} --tsconfig own.json`);
  const second = await project.run(`"${everytest}" ${command} --no-session`);
  expect(second.stdout).toMatch(/\[small phone\][^]*1 failed/);
});

test('a secret in the options stays hidden', async ({ project }) => {
  project.write({ 'a.spec.ts': STOPS });
  const secret = `word-${Date.now()}`;
  project.env.SHOP_PASSWORD = secret;
  const { said } = await project.checkAgain('--continue=always', `--output=${secret}`);
  expect(said).toContain('Run it again: everytest check a.spec.ts:2\n');
  expect(said).toContain('To carry on from there, repeat what you ran, with all its options. The command above starts over.');
  expect(said).not.toContain(secret);
});

test('a variable for flows is not repeated, as it may be a secret', async ({ project }) => {
  project.write({ 'a.spec.ts': STOPS });
  const { stdout } = await project.checkAgain('--continue=always', '--env', 'WORD=hidden');
  expect(stdout).toContain('To carry on from there, repeat what you ran, with all its options. The command above starts over.');
  expect(stdout).not.toContain('hidden');
});

test('the report says which steps were not done again', async ({ project }) => {
  project.write({ 'a.spec.ts': STOPS });
  await project.checkAgain('--continue=always');
  project.edit('a.spec.ts', "toHaveTitle('Three',", "toHaveTitle('Two');\n  await expect(page.locator('p')).toHaveText('Three',");
  expect((await project.checkAgain('--continue=always')).stdout).toContain('Carried on');
  const [{ steps }] = project.lastRun().tests;
  expect(steps.map(({ kept }) => kept ?? false)).toEqual([true, true, false, false]);
  expect(steps[1].steps[0].kept).toBe(true);
});

const HOME = process.platform === 'win32' ? 'USERPROFILE' : 'HOME';
for (const [what, variable] of [['home directory', HOME], ['cache', 'XDG_CACHE_HOME']]) {
  test(`a test is kept, however long the path of the ${what} is`, async ({ project }) => {
    project.write({ 'a.spec.ts': STOPS, [`${'long/'.repeat(30)}file`]: '' });
    if (variable === HOME) project.env.XDG_CACHE_HOME = null;
    project.env[variable] = project.at('long/'.repeat(30));
    expect((await project.checkAgain('--continue=always')).stdout).toContain('It waits where it stopped');
    expect((await project.stop()).stdout).toContain('  stopped 1 session:\n');
  });
}

test('it says when nothing can be kept', async ({ project }) => {
  test.skip(process.platform === 'win32', 'Windows itself knows where the home directory is');
  project.write({ 'a.spec.ts': STOPS });
  Object.assign(project.env, { XDG_CACHE_HOME: null, HOME: null });
  const { stdout, stderr } = await project.checkAgain('--continue=always');
  expect(stderr).toContain('no session could start, so nothing is kept for the next run: there is no home directory');
  expect(stdout).toContain('1 failed');
});
