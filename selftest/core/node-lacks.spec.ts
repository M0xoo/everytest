// What the Node runtime does not do yet, it says. Doing something else instead could pass a test that should fail.
import { expect, test } from '../project';

const CALLS = {
  'page.close({ runBeforeUnload: true })': 'page.close() with the option "runBeforeUnload"',
  'context.storageState({ indexedDB: true })': 'context.storageState() with the option "indexedDB"',
  'page.frames()': 'page.frames()',
};

test('what Node would leave out fails the test', async ({ project }) => {
  const tests = Object.keys(CALLS).map((call, at) => `test('${at}', async ({ page, context }) => { await ${call}; });`);
  const same = `test('what changes nothing', async ({ page, context }) => {
    await context.storageState({ indexedDB: false });
    await page.close({ runBeforeUnload: false });
  });`;
  project.write({ 'a.spec.ts': [`import { test } from '@playwright/test';`, ...tests, same].join('\n') });
  project.env.EVERYTEST_RUNTIME = 'node';
  const { stdout } = await project.check();
  for (const said of Object.values(CALLS)) expect(stdout).toContain(`${said} is not supported by EveryTest yet`);
  expect(stdout).toContain(`${tests.length} failed, 1 passed`);
});
