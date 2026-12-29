import { test, expect } from 'everytest';

test('goes on with an app that is gone', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Crash' }).click();
  await expect(desktop.getByText('1 notes')).toBeVisible();
});

test('gets an app of its own after that', async ({ desktop }) => {
  await expect(desktop.getByText('0 notes')).toBeVisible();
});
