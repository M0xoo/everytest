import { test, expect } from 'everytest';

test('goes on with an app that is gone', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Crash' }).click();
  await expect(desktop.getByTestId('summary')).toHaveText('1 notes');
});

test('gets an app of its own after that', async ({ desktop }) => {
  await expect(desktop.getByTestId('summary')).toHaveText('0 notes, yellow, size 12');
});
