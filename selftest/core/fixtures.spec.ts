// What the config says for an option feeds the fixtures that build on it. Replacing them would test something else without a word.
import { everytest, expect, test } from '../project';

test('a fixture builds on the option of a plugin', async ({ project }) => {
  project.write({
    'everytest.config.ts': 'export default { use: { terminalOptions: { columns: 100 } } };',
    'a.spec.ts': `import { test as base, expect } from 'everytest';
base.extend({ terminalOptions: async ({ terminalOptions }, use) => use({ ...terminalOptions, rows: 7 }) })('both', async ({ terminal }) => {
  await terminal.run('stty size');
  await expect(terminal.getByText('7 100')).toBeVisible();
});`,
    'b.spec.ts': `import { test as base, expect } from 'everytest';
base.extend({ databaseOptions: async ({ databaseOptions }, use) => use({ file: databaseOptions ?? 'nothing' }) })('unset', ({ databaseOptions }) => {
  expect(databaseOptions).toEqual({ file: 'nothing' });
});`,
  });
  expect((await project.check()).said).toContain('2 passed');
});

const WRONG = {
  'the "nobody" fixture references itself, but does not have a base implementation': '{ nobody: async ({ nobody }, use) => use(nobody) }',
  'the fixtures "one" -> "two" -> "one" form a dependency cycle':
    '{ one: async ({ two }, use) => use(two), two: async ({ one }, use) => use(one) }',
  'the config sets the "late" fixture, but only options can be set there: declare it with { option: true }':
    "{ late: async ({}, use) => use('fixture') }",
};

for (const runtime of ['native', 'node']) {
  for (const [said, fixtures] of Object.entries(WRONG)) {
    test(`${said}, in ${runtime}`, async ({ project }) => {
      const name = fixtures.match(/\w+/)![0];
      project.write({
        'playwright.config.ts': `export default { use: { late: 'config' } };`,
        'a.spec.ts': `import { test as base } from '@playwright/test';
const test = base.extend(${fixtures});
test('never runs', ({ ${name} }) => {});`,
      });
      const { stdout, stderr, exitCode } = await project.run([everytest, 'check', '--no-session'], { EVERYTEST_RUNTIME: runtime });
      expect(stdout + stderr).toContain(said);
      expect(exitCode).toBe(1);
    });
  }
}

test('a file whose test comes from another file can use what plugins bring', async ({ project }) => {
  project.write({
    'base.ts': `import { test as base, expect } from 'everytest';
export const test = base.extend({ orders: async ({ database }, use) => {
  await database.run('CREATE TABLE orders (id INTEGER)');
  await use(database.table('orders'));
} });
export { expect };`,
    'a.spec.ts': `import { test, expect } from './base';
test('is empty', async ({ database, orders }) => {
  await expect(orders).toBeEmpty();
  await expect(database.table('orders')).toBeEmpty();
});`,
  });
  const { said, exitCode } = await project.check();
  expect(said).not.toContain('Node runs');
  expect(said).toMatch(/^ {2}1 passed/m);
  expect(exitCode).toBe(0);
});
