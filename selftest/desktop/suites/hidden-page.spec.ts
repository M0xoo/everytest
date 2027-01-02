import { test, expect } from 'everytest';

const app = '../../../examples/desktop/app/build/Workbench.app';
const env = { WORKBENCH_STAYS_HIDDEN: '1' };

for (const shown of [false, true]) {
  test.describe(shown ? 'shown' : 'hidden', () => {
    test.use({ desktopOptions: { app, env, shown } });

    test('draws its page and scrolls it smoothly', async ({ desktop }) => {
      await expect(desktop.getByText('60 frames', { exact: true })).toBeVisible({ timeout: 10_000 });
      await desktop.getByText('Topic 30', { exact: true }).scrollIntoView({ timeout: 5_000 });
      await expect(desktop.getByText('Topic 30', { exact: true })).toBeVisible();
      await expect(desktop.getByText('Topic 1', { exact: true })).toBeHidden();
    });
  });
}
