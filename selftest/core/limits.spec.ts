// Every part of a run comes to an end, and says what it waited for.
import { expect, test } from '../project';

const NEVER = 'await new Promise(() => {});';
const LATER = ', and 5 s later its code still did not wait for anything';

/** What each file says besides its passing test, and the first error of that test. */
const FILES = [
  ['a loop in a test', `test('a', () => { while (true) {} });`, `Test timeout of 500ms exceeded${LATER}`],
  ['a wait in afterEach', `test('a', () => {}); test.afterEach(async () => { ${NEVER} });`, 'Test timeout of 500ms exceeded while cleaning up.'],
  ['a wait in afterAll', `test('a', () => {}); test.afterAll(async () => { ${NEVER} });`, '"afterAll" hook timeout of 500ms exceeded.'],
  ['a loop in afterAll', `test('a', () => {}); test.afterAll(() => { while (true) {} });`, `"afterAll" hook timeout of 500ms exceeded${LATER}`],
  ['a wait in a fixture', `const own = test.extend({ it: async ({}, use) => { await use(1); ${NEVER} } }); own('a', ({ it }) => {});`, 'Fixture "it" timeout of 500ms exceeded during teardown.'],
  ['more time in afterAll', `test('a', () => {}); test.afterAll(async () => { test.setTimeout(20000); await new Promise((done) => setTimeout(done, 900)); });`, undefined],
  ['more time in the test', `test('a', async () => { test.setTimeout(20000); await new Promise((done) => setTimeout(done, 900)); });`, undefined],
  ['afterAll between tests', `test.describe('one', () => { test('a', () => {}); test.afterAll(() => { throw new Error('mine'); }); }); test('b', () => {});`, 'mine'],
] as const;

/** What hangs outside of every test, and what the run says it waited for. */
const STAGES = [
  ['the global setup', { 'setup.ts': `export default async () => { ${NEVER} };` }, `globalSetup: './setup.ts',`, 'The global setup did not end'],
  ['the global teardown', { 'setup.ts': `export default async () => { ${NEVER} };` }, `globalTeardown: './setup.ts',`, 'The global teardown did not end'],
  ['a file', { 'b.spec.ts': `import 'node:fs'; ${NEVER}` }, '', 'Loading b.spec.ts did not end'],
  ['a loop in a file', { 'b.spec.ts': `while (true) {}` }, '', 'Loading b.spec.ts did not end'],
] as const;

test.describe.configure({ timeout: 30_000 });

for (const runtime of ['native', 'node']) {
  test(`tests and their clean-up end at a limit: ${runtime}`, async ({ project }) => {
    project.write({ 'everytest.config.ts': 'export default { timeout: 500 };' });
    project.write(Object.fromEntries(FILES.map(([title, code]) => [`${title.replaceAll(' ', '-')}.spec.ts`, `import { test } from '@playwright/test';\n${code}`])));
    project.env.EVERYTEST_RUNTIME = runtime;
    const { stdout, exitCode } = await project.check('--reporter=json', '-j', '4');
    const said = Object.fromEntries(JSON.parse(stdout).suites.map((file) => {
      const [first] = [...(file.specs ?? []), ...(file.suites ?? []).flatMap(({ specs }) => specs)].filter(({ title }) => title === 'a');
      return [file.title.replace('.spec.ts', '').replaceAll('-', ' '), first.tests[0].results[0].errors[0]?.message];
    }));
    for (const [title, , message] of FILES) {
      if (message) expect(said[title], title).toContain(message);
      else expect(said[title], title).toBeUndefined();
    }
    expect(exitCode).toBe(1);
  });

  for (const [title, files, config, message] of STAGES) {
    test(`globalTimeout ends ${title}: ${runtime}`, async ({ project }) => {
      project.write({ 'a.spec.ts': `import { test } from '@playwright/test';\ntest('a', () => {});`, ...files });
      project.write({ 'everytest.config.ts': `export default { ${config} globalTimeout: 1500 };` });
      project.env.EVERYTEST_RUNTIME = runtime;
      const { said, exitCode } = await project.check();
      expect(said).toContain(`the run took longer than its globalTimeout of 1.5 s: ${message}`);
      expect(exitCode).toBe(1);
    });
  }

  test(`every stage has a limit of its own: ${runtime}`, async ({ project }) => {
    project.write({ 'a.spec.ts': `import { test } from '@playwright/test';\ntest('a', () => {});`, 'setup.ts': `export default async () => { ${NEVER} };` });
    project.env.EVERYTEST_RUNTIME = runtime;
    for (const [config, stage] of [[`export default { globalSetup: './setup.ts' };`, 'The global setup'], [`import 'node:fs'; ${NEVER} export default {};`, 'Loading the config']]) {
      project.write({ 'everytest.config.ts': config });
      const { said, exitCode } = await project.check('--stage-timeout', '1500');
      expect(said).toContain(`${stage} took longer than 1.5 s`);
      expect(exitCode).toBe(1);
    }
  });
}

test('a report that Playwright writes has a limit, too', async ({ project }) => {
  project.write({
    'a.spec.ts': `import { test } from '@playwright/test';\ntest('a', () => {});`,
    'node_modules/@playwright/test/package.json': '{ "name": "@playwright/test", "version": "1.0.0" }',
    'node_modules/@playwright/test/cli.js': `console.log('begins'); setInterval(() => {}, 1000);`,
  });
  const { said, exitCode } = await project.check('--reporter=perfetto', '--stage-timeout', '1500');
  expect(said).toContain('1 passed');
  expect(said).toContain('The perfetto report took longer than 1.5 s');
  expect(exitCode).toBe(1);
});
