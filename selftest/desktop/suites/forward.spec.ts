import { test, expect } from 'everytest';

test.use({ desktopOptions: { app: '../../../examples/desktop/app/build/Notes.app', env: { NOTES_COMES_FORWARD: '1' } } });

test('uses an app that comes to the front as it starts', async ({ desktop }) => {
  await desktop.getByTestId('title').fill('Milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('Milk', { exact: true })).toBeVisible();
  // Longer than any app may take until it is behind again.
  await new Promise((done) => setTimeout(done, 3_000));
  await expect(desktop.getByTestId('summary')).toHaveText('1 notes, yellow, size 12');
});
