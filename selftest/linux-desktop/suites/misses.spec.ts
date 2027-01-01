import { test, expect } from 'everytest';

test('expects a note that is not there', async ({ desktop }) => {
  await desktop.getByPlaceholder('Title').fill('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('2 notes')).toBeVisible({ timeout: 2_000 });
});

test('clicks what is not there', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Archive' }).click();
});

test('clicks what is disabled', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Add' }).click();
});
