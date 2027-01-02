import { test, expect } from 'everytest';

test.use({ desktopOptions: { app: '../../../compat/playwright/electron/node_modules/electron/dist/electron.exe', args: ['../../electron/app'] } });

test('adds tasks', async ({ desktop }) => {
  for (const name of ['Milk', 'Bread', 'Eggs']) {
    await desktop.getByRole('textbox').fill(name);
    await desktop.getByRole('button', { name: 'Add' }).click();
    await expect(desktop.getByRole('checkbox', { name })).toBeVisible();
  }
  await desktop.getByRole('checkbox', { name: 'Bread' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'Bread' })).toBeChecked();
});
