// Goes through tests step by step with `--debug`, as somebody at a terminal does.
import { everytest, expect, Project, test } from '../project';

const SPEC = `import { expect, test } from 'everytest';
test('first', async () => {
  test.setTimeout(1);
  await expect.poll(() => 1).toBe(1);
  console.log('one is over');
  await expect.poll(() => 2).toBe(2);
  await expect.poll(() => 3).toBe(3);
  console.log('first is over');
});
test('second', async () => {
  await expect.poll(() => 4).toBe(4);
  console.log('second is over');
});
`;
const PAGE = `import { test } from '@playwright/test';
test('stops', async ({ page }) => {
  await page.setContent('one');
  await page.setContent('two');
  await page.pause();
  console.log('went on');
});
`;

for (const runtime of [null, 'node']) {
  const by = runtime ?? 'Rust';
  const asked = (project: Project, env = {}) => ({ cwd: project.directory, env: { ...project.env, EVERYTEST_RUNTIME: runtime, ...env }, columns: 120, rows: 60 });

  for (const [how, options, env] of [['--debug', ['--debug'], {}], ['PWDEBUG', [], { PWDEBUG: '1' }]] as const) {
    test(`${how} stops before each step, by ${by}`, async ({ project, terminal }) => {
      project.write({ 'a.spec.ts': SPEC });
      await terminal.run([everytest, 'check', ...options], asked(project, env));
      await expect(terminal.getByText("> await expect.poll(() => 1).toBe(1);")).toBeVisible({ timeout: 60_000 });
      await expect(terminal.getByText('a.spec.ts:4')).toBeVisible();
      await expect(terminal.getByText('one is over')).not.toBeVisible();
      await terminal.press('Enter');
      await expect(terminal.getByText("> await expect.poll(() => 2).toBe(2);")).toBeVisible();
      await expect(terminal.getByText('one is over')).toBeVisible();
      await expect(terminal.getByText('first is over')).not.toBeVisible();
      await terminal.submit('c');
      await expect(terminal.getByText("> await expect.poll(() => 4).toBe(4);")).toBeVisible();
      await expect(terminal.getByText('first is over')).toBeVisible();
      await expect(terminal.getByText("> await expect.poll(() => 3).toBe(3);")).not.toBeVisible();
      await expect(terminal.getByText('second is over')).not.toBeVisible();
      await terminal.press('Enter');
      await expect(terminal.getByText('2 passed')).toBeVisible();
      await terminal.waitForExit();
      await expect(terminal).toHaveExitCode(0);
    });
  }

  test(`page.pause() stops a test that goes on by itself, by ${by}`, async ({ project, terminal }) => {
    test.skip(!process.env.CI, 'it opens a window');
    test.skip(process.platform === 'linux' && !process.env.DISPLAY, 'there is no screen');
    project.write({ 'a.spec.ts': PAGE });
    await terminal.run([everytest, 'check', '--debug'], asked(project));
    await expect(terminal.getByText("> await page.setContent('one');")).toBeVisible({ timeout: 60_000 });
    await terminal.submit('c');
    await expect(terminal.getByText('> await page.pause();')).toBeVisible();
    await expect(terminal.getByText("> await page.setContent('two');")).not.toBeVisible();
    await expect(terminal.getByText('went on')).not.toBeVisible();
    await terminal.press('Enter');
    await expect(terminal.getByText('1 passed')).toBeVisible();
  });
}

test('without a terminal nobody could go on', async ({ project }) => {
  project.write({ 'a.spec.ts': "import { test } from 'everytest';\ntest('passes', () => {});\n" });
  expect(await project.check('--debug')).toMatchObject({ exitCode: 1, stderr: expect.stringContaining('needs a terminal') });
  expect((await project.check('--debug', '--list')).exitCode).toBe(0);
  project.env.PWDEBUG = '1';
  expect(await project.check()).toMatchObject({ exitCode: 0, stderr: expect.stringContaining('PWDEBUG does nothing here') });
  project.env.PWDEBUG = '0';
  expect((await project.check()).stderr).not.toContain('PWDEBUG');
});
