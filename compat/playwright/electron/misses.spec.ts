import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

const APP = join(__dirname, 'example/app');

test('expects a task that is not there', async () => {
  const app = await electron.launch({ args: [APP] });
  const window = await app.firstWindow();
  await expect(window.getByLabel('Fly to the moon')).toBeChecked({ timeout: 2_000 });
});

test('starts an app that is not there', async () => {
  await electron.launch({ args: [join(__dirname, 'nowhere')], timeout: 8_000 });
});

test('goes on with an app that ended', async () => {
  const app = await electron.launch({ args: [APP] });
  const window = await app.firstWindow();
  await app.evaluate(({ app }) => app.exit(3)).catch(() => {});
  await window.getByRole('button').first().click({ timeout: 3_000 });
});
