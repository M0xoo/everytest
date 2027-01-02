// The reports for other programs are the files that Playwright writes, and those for people say what an agent has to know.
import { randomUUID } from 'node:crypto';
import { mkdirSync, readFileSync, symlinkSync } from 'node:fs';
import { join } from 'node:path';
import { run } from './playwright';
import { expect, everytest, Project, test } from '../project';

/** What has to be the same: not how long it took, which worker did it, or how an error is worded. */
const LEFT_OUT = ['duration', 'startTime', 'workerIndex', 'parallelIndex', 'stack', 'snippet', 'actualWorkers'];

const firstLine = (text: string) => text.replace(/\x1b\[\d+m/g, '').replace(/^Error: /, '').replace(/ \/\/ .*$/m, '').split('\n')[0];

function essence(value, name?: string) {
  if (Array.isArray(value)) {
    const items = value.filter((item) => item?.name !== 'error-context').map((item) => essence(item));
    const place = ({ title, line }) => `${title} ${String(line).padStart(4, '0')}`;
    return name === 'suites' ? items.sort((a, b) => (place(a) < place(b) ? -1 : 1)) : items;
  }
  if (typeof value === 'string') return name === 'message' ? firstLine(value) : value.replace(/^.*test-results/, '').replace(/\x1b\[\d+m/g, '');
  if (value === null || typeof value !== 'object') return value;
  const entries = Object.entries(value).filter(([key, inner]) => !LEFT_OUT.includes(key) && inner !== undefined);
  return Object.fromEntries(entries.sort(([a], [b]) => (a < b ? -1 : 1)).map(([key, inner]) => [key, essence(inner, key)]));
}

function json(text: string) {
  const { suites, stats, errors, config } = JSON.parse(text);
  const { rootDir, forbidOnly, fullyParallel, globalTimeout, maxFailures } = config;
  const projects = config.projects.map(({ name, id, retries, repeatEach, timeout, testDir }) => ({ name, id, retries, repeatEach, timeout, testDir }));
  const known = { rootDir, forbidOnly, fullyParallel, globalTimeout, maxFailures, projects };
  return JSON.stringify(essence({ suites, stats, errors, config: known }), undefined, 1);
}

function junit(text: string) {
  const plain = text
    .replace(/\x1b?\[\d+m/g, '')
    .replace(/(message="expect[^"]*?) \/\/ [^"]*"/g, '$1"')
    .replace(/(time|timestamp)="[^"]*"/g, '$1=""')
    .replace(/<(failure|error)([^>]*)>\n<!\[CDATA\[[^]*?\]\]>/g, '<$1$2>')
    .replace(/<stackTrace>[^]*?<\/stackTrace>/g, '')
    .replace(/\n\[\[ATTACHMENT\|[^\]]*error-context.md\]\]\n/g, '')
    .replace(/\n?Warning: attachment \S*error-context.md is missing/g, '')
    .replace(/<system-err>\s*<!\[CDATA\[\]\]>\s*<\/system-err>\n/g, '')
    .replace(/<system-out>\s*<!\[CDATA\[\]\]>\s*<\/system-out>\n/g, '');
  const [head, ...suites] = plain.split('<testsuite ');
  return [head.trim(), ...suites.map((suite) => suite.replace('\n</testsuites>', '').trim()).sort()].join('\n<testsuite ');
}

function github(text: string) {
  const errors = text.split('\n').filter((line) => line.startsWith('::error'));
  // Without a place in the code, Playwright says only the file, and EveryTest where the test is.
  const places = errors.map((line) => line.split('::')[1].replaceAll('\\', '/').replace(/(takes too long|should fail),line=.*/, '$1'));
  return [...new Set(places)].sort().join('\n');
}

const JUNIT_OPTIONS = {
  PLAYWRIGHT_JUNIT_INCLUDE_RETRIES: '1',
  PLAYWRIGHT_JUNIT_INCLUDE_PROJECT_IN_TEST_NAME: '1',
  PLAYWRIGHT_JUNIT_ADD_FILE_ATTRIBUTE: '1',
  PLAYWRIGHT_JUNIT_SUITE_NAME: 'a & b',
};

test.describe('for other programs', () => {
  test.beforeEach(({ project }) => project.copy(join(__dirname, 'suites/reports')));

  for (const [name, reporter, read, env] of [
    ['json', 'json', json, {}],
    ['junit', 'junit', junit, {}],
    ['junit with options', 'junit', junit, JUNIT_OPTIONS],
    ['github', 'github', github, {}],
  ] as const) {
    test(name, async ({ project }) => {
      const { stdout, exitCode } = await run(project, [`--reporter=${reporter}`], { CI: '1', GITHUB_WORKSPACE: project.directory, ...env });
      expect(exitCode).toBe(1);
      const said = read(stdout).replaceAll(JSON.stringify(project.directory).slice(1, -1), '<project>').replaceAll(/(<project>|file="tests)[^"]*/g, (path) => path.replaceAll(/\\+/g, '/'));
      expect(`${said}\n`).toMatchSnapshot(['reporters', `${name.replaceAll(' ', '-')}.txt`]);
    });
  }

  test('the page of a job on GitHub shows what failed, as text', async ({ project }) => {
    project.write({ 'tests/c.spec.ts': `import { test } from '@playwright/test';
test('works', () => {});
test('<b>breaks</b> @everyone', () => { throw new Error('\`\`\`\\n[here](https://evil.example) ' + process.env.API_TOKEN); });`, 'page.md': 'before\n' });
    const page = join(project.directory, 'page.md');
    const hidden = randomUUID();
    const env = { GITHUB_STEP_SUMMARY: page, API_TOKEN: hidden };
    const { exitCode } = await run(project, ['c.spec', '--reporter=github', '--retries=0'], env);
    expect(exitCode).toBe(1);
    const text = readFileSync(page, 'utf8').replaceAll('\\', '/');
    expect(text).toMatch(/^before\n### EveryTest: 1 failed, 1 passed \(.*\)\n\n````text\n/);
    expect(text).toContain('tests/c.spec.ts:3 › <b>breaks</b> @everyone');
    expect(text).toMatch(/```\n\s*\[here\]\(https:\/\/evil\.example\)[^]*\n````\n\n$/);
    expect(text).not.toContain(hidden);

    // Results do not depend on that page.
    const lost = await run(project, ['c.spec', '--reporter=github', '-g', 'works'], { GITHUB_STEP_SUMMARY: join(project.directory, 'nowhere/page.md') });
    expect(lost.stdout).toContain('the page of this job on GitHub does not show the results');
    expect(lost.exitCode).toBe(0);
  });

  test.describe('of a run that took too long', () => {
    test.beforeEach(({ project }) => project.write({ 'tests/b.spec.ts': `import { test } from '@playwright/test';
test('is over', () => {});
test('goes on', () => new Promise(() => {}));
test('comes later', () => {});` }));

    test('junit', async ({ project }) => {
      const { stdout, exitCode } = await run(project, ['b.spec', '--global-timeout=4000', '--reporter=junit']);
      expect(exitCode).toBe(1);
      expect(`${junit(stdout)}\n`).toMatchSnapshot(['reporters', 'junit-took-too-long.txt']);
    });

    // Playwright knows this status too, but says `skipped` when its worker does not stop in time.
    test('json', async ({ project }) => {
      const { stdout } = await project.check('b.spec', '--global-timeout=4000', '--reporter=json');
      const { errors, stats, suites } = JSON.parse(stdout);
      expect(errors).toEqual([{ message: 'Timed out waiting 4s for the test suite to run' }]);
      expect(stats).toMatchObject({ expected: 1, skipped: 2, unexpected: 0, flaky: 0 });
      const tests = suites[0].specs.map(({ tests: [{ status, results }] }) => [status, ...results.map((result) => result.status)]);
      expect(tests).toEqual([['expected', 'passed'], ['skipped', 'interrupted'], ['skipped']]);
    });
  });
});

for (const runtime of ['native', 'node']) {
  test(`a test that was running when the time was up, in ${runtime === 'node' ? 'Node' : 'Rust'}`, async ({ project }) => {
    project.env.EVERYTEST_RUNTIME = runtime;
    project.write({ 'a.spec.ts': `import { test } from '@playwright/test';
test('goes on', () => new Promise(() => {}));
test('fails', () => { throw new Error('first'); });` });
    const start = Date.now();
    const { stdout } = await project.check('--global-timeout=4000', '--timeout=60000', '-j2', '--fully-parallel');
    expect(Date.now() - start).toBeLessThan(30_000);
    expect(stdout).toContain('1 failed, 1 interrupted');
    const { totals, tests } = project.lastRun();
    expect(totals).toMatchObject({ failed: 1, interrupted: 1, did_not_run: 0 });
    expect(tests.map(({ verdict }) => verdict)).toEqual(['interrupted', 'failed']);
  });
}

test.describe('what Playwright has to write', () => {
  /** A Playwright that does as much of `merge-reports` as EveryTest sees. */
  const install = (project: Project, cli: string) =>
    project.write({
      'a.spec.ts': "import { test } from 'everytest';\ntest('passes', () => {});\n",
      'node_modules/@playwright/test/package.json': '{ "name": "@playwright/test", "version": "1.0.0" }',
      'node_modules/@playwright/test/cli.js': cli,
    });

  test('is there when the cache is behind a link', async ({ project }) => {
    install(project, `const { pathToFileURL } = require('node:url');
    import(pathToFileURL(process.argv[process.argv.indexOf('--config') + 1])).then(async config => {
      require('node:fs').writeFileSync('written', process.argv[2]);
      const [last] = config.default.reporter.at(-1);
      new (await import(pathToFileURL(last))).default().onEnd();
    });`);
    mkdirSync(project.at('real'));
    symlinkSync(project.at('real'), project.at('linked'));
    project.env.XDG_CACHE_HOME = project.at('linked');
    const { said, exitCode } = await project.check('--reporter=perfetto');
    expect(project.has('written'), said).toBe(true);
    expect(project.read('written')).toBe('merge-reports');
    expect(said).not.toContain('!');
    expect(exitCode).toBe(0);
  });

  test('fails the command when it is not written, and says so', async ({ project }) => {
    install(project, '');
    const { said, exitCode } = await project.check('--reporter=perfetto');
    expect(said).toContain('! no perfetto report: Playwright ended before it was written');
    expect(exitCode).toBe(1);
  });
});
