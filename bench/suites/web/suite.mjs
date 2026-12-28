import { execFileSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { join } from 'node:path';

const REPAIRED = 'deletes a todo';
const mocha = ({ at, report, atOnce, only }) => ({
  // Mocha runs files at once, and has only the xunit reporter for them.
  command: [join(at, 'node_modules/.bin/mocha'), ...(atOnce > 1 ? ['--parallel', '--jobs', String(atOnce)] : []),
    '--reporter', 'xunit', '--reporter-option', `output=${join(report, 'report.xml')}`, ...(only ? ['test/clearing.test.js', '-g', REPAIRED] : ['test/*.test.js'])],
});

export default {
  platform: 'web',
  name: 'TodoMVC',
  tests: [
    'adds a todo', 'adds three todos', 'trims spaces',
    'completes a todo', 'completes all todos', 'opens a completed todo again',
    'edits a todo', 'cancels an edit', 'removes a todo edited to nothing',
    'deletes a todo', 'clears the completed todos', 'shows only the active todos',
  ],
  copies: 17,
  repaired: REPAIRED,
  servers: ['server.mjs'],
  async ready() {
    for (let i = 0; i < 100; i++) {
      if (await fetch('http://127.0.0.1:4199/').then(({ ok }) => ok, () => false)) return;
      await new Promise((done) => setTimeout(done, 50));
    }
    throw new Error('the app does not answer');
  },
  /** All that the app stored, page by page. */
  effect(lines) {
    const pages = Map.groupBy(lines('log'), (line) => line.split(' ', 1)[0]);
    // An edit that ends is stored once more as it is, and a page that closes at that moment may not get to say so.
    return [...pages.values()].map((all) => all.map((line) => line.slice(line.indexOf(' ') + 1)).filter((list, i, lists) => list !== lists[i - 1]).join(' '));
  },
  /** Every tool that lets us choose drives the headless shell that Playwright brings. */
  prepare({ tools, must, work }) {
    const env = {};
    must('npx', ['--yes', 'playwright@1.66.1', 'install', '--with-deps', '--only-shell', 'chromium'], work);
    const cache = process.env.PLAYWRIGHT_BROWSERS_PATH ?? join(process.env.HOME, '.cache/ms-playwright');
    const folder = join(cache, readdirSync(cache).find((name) => name.startsWith('chromium_headless_shell-')));
    env.BROWSER = join(folder, readdirSync(folder, { recursive: true }).find((file) => file.endsWith('/chrome-headless-shell')));
    env.EVERYTEST_CHROMIUM = env.BROWSER;
    if (tools.some(({ name }) => name === 'Selenium' || name === 'WebdriverIO')) {
      const version = /[\d.]{7,}/.exec(execFileSync(env.BROWSER, ['--version'], { encoding: 'utf8' }))[0];
      must('npx', ['--yes', '@puppeteer/browsers@3.3.3', 'install', `chromedriver@${version}`, '--path', join(work, 'driver')], work);
      const driver = readdirSync(join(work, 'driver'), { recursive: true }).find((file) => file.endsWith('/chromedriver'));
      env.CHROMEDRIVER_PATH = join(work, 'driver', driver);
    }
    const cypress = tools.find((tool) => tool.name === 'Cypress');
    if (cypress) {
      must('npx', ['cypress', 'install'], cypress.at);
      must('npx', ['cypress', 'verify'], cypress.at);
    }
    return env;
  },
  tools: [
    {
      name: 'EveryTest',
      folder: 'playwright',
      repeat: { files: /\.spec\.ts$/ },
      edit: { file: 'tests/clearing.spec.ts', right: "'2 items left'", wrong: "'3 items left'" },
      run: ({ everytest, report, atOnce, warm, only }) => ({
        command: [everytest, 'check', ...(warm ? [] : ['--no-session']), '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['clearing', '-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Playwright',
      version: '1.66.1',
      how: 'headless shell',
      folder: 'playwright',
      repeat: { files: /\.spec\.ts$/ },
      edit: { file: 'tests/clearing.spec.ts', right: "'2 items left'", wrong: "'3 items left'" },
      run: ({ at, report, atOnce, only }) => ({
        command: [join(at, 'node_modules/.bin/playwright'), 'test', '-j', String(atOnce), '--reporter', 'list,junit', ...(only ? ['clearing', '-g', REPAIRED] : [])],
        env: { PLAYWRIGHT_JUNIT_OUTPUT_FILE: join(report, 'report.xml') },
      }),
    },
    {
      name: 'Cypress',
      version: '16.7.0',
      // It cannot drive a headless shell. Its own browser starts faster than Chrome.
      how: 'its own Electron, no video, one file after another',
      folder: 'cypress',
      isSerial: true,
      repeat: { files: /\.cy\.js$/ },
      edit: { file: 'cypress/e2e/clearing.cy.js', right: "'2 items left'", wrong: "'3 items left'", only: ["it('deletes a todo'", "it.only('deletes a todo'"] },
      run: ({ at, report, only }) => ({
        command: [join(at, 'node_modules/.bin/cypress'), 'run', '--reporter', 'junit', '--reporter-options', `mochaFile=${join(report, '[hash].xml')}`,
          ...(only ? ['--spec', 'cypress/e2e/clearing.cy.js'] : [])],
      }),
    },
    {
      name: 'Puppeteer',
      version: '26.3.0',
      how: 'Mocha, one browser per file, a new context per test',
      folder: 'puppeteer',
      repeat: { files: /\.test\.js$/ },
      edit: { file: 'test/clearing.test.js', right: "'2 items left'", wrong: "'3 items left'" },
      run: mocha,
    },
    {
      name: 'Selenium',
      version: '4.55.0',
      how: 'Mocha, one browser per file, storage emptied between tests',
      folder: 'selenium',
      repeat: { files: /\.test\.js$/ },
      edit: { file: 'test/clearing.test.js', right: "'2 items left'", wrong: "'3 items left'" },
      run: mocha,
    },
    {
      name: 'WebdriverIO',
      version: '10.2.0',
      how: 'one browser per file, storage emptied between tests',
      folder: 'webdriverio',
      repeat: { files: /\.test\.js$/ },
      edit: { file: 'test/clearing.test.js', right: "'2 items left'", wrong: "'3 items left'" },
      run: ({ at, report, atOnce, only }) => ({
        command: [join(at, 'node_modules/.bin/wdio'), 'run', 'wdio.conf.js', '--maxInstances', String(atOnce),
          ...(only ? ['--spec', 'test/clearing.test.js', '--mochaOpts.grep', REPAIRED] : [])],
        env: { REPORT: report },
      }),
    },
  ],
};
