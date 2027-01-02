import { test, expect } from 'everytest';

const app = '../../../examples/desktop/app/build/Workbench.app';
const env = { WORKBENCH_STAYS_HIDDEN: '1' };

test.describe('an app that stays hidden', () => {
  test.use({ desktopOptions: { app, env } });

  test('says that its page scrolls smoothly only where it can be seen', async ({ desktop }) => {
    await expect(desktop.getByText('Topic 1', { exact: true })).toBeVisible({ timeout: 10_000 });
    await expect(desktop.getByText('Topic 30', { exact: true }).click({ timeout: 5_000 })).rejects.toThrow('this web page scrolls smoothly');
  });
});

test.describe('an app that is shown', () => {
  test.use({ desktopOptions: { app, env, shown: true } });

  test('scrolls its page smoothly', async ({ desktop }) => {
    await expect(desktop.getByText('Topic 1', { exact: true })).toBeVisible({ timeout: 10_000 });
    await desktop.getByText('Topic 30', { exact: true }).click({ timeout: 5_000 });
    await expect(desktop.getByText('Topic 30', { exact: true })).toBeVisible();
  });
});
