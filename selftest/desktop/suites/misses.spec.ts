import { test, expect } from 'everytest';

test('expects a note that is not there', async ({ desktop }) => {
  await desktop.getByTestId('title').fill('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByTestId('summary')).toHaveText('2 notes, yellow, size 12', { timeout: 3_000 });
});

test('clicks what is not there', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Archive' }).click();
});
