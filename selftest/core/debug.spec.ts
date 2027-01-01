// Goes through tests step by step with `--debug`, as somebody at a terminal does.
import { everytest, expect, Project, test } from '../project';

const SPEC = `import { test } from 'everytest';
test('first', async ({ terminal }) => {
  test.setTimeout(1);
  await terminal.run('cat');
  console.log('runs by now');
  await terminal.type('x');
  await terminal.type('y');
  console.log('first is over');
});
test('second', async ({ terminal }) => {
  await terminal.run('sort');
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
      await expect(terminal.getByText("> await terminal.run('cat');")).toBeVisible({ timeout: 60_000 });
      await expect(terminal.getByText('a.spec.ts:4')).toBeVisible();
      await expect(terminal.getByText('runs by now')).not.toBeVisible();
      await terminal.press('Enter');
      await expect(terminal.getByText("> await terminal.type('x');")).toBeVisible();
      await expect(terminal.getByText('runs by now')).toBeVisible();
      await expect(terminal.getByText('first is over')).not.toBeVisible();
      await terminal.submit('c');
      await expect(terminal.getByText("> await terminal.run('sort');")).toBeVisible();
      await expect(terminal.getByText('first is over')).toBeVisible();
      await expect(terminal.getByText("> await terminal.type('y');")).not.toBeVisible();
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
