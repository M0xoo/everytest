import { test, expect } from 'everytest';

// Not written here, as a failure shows the lines around it.
const typed = process.env.TYPED!;

test('types what nobody may read, and fails', async ({ desktop }) => {
  await desktop.getByRole('textbox', { name: 'Name' }).fill('Ada Lovelace');
  await desktop.getByRole('textbox', { name: 'Secret' }).fill(typed);
  await expect(desktop.getByText(`${typed.length} letters`)).toBeVisible();
  await desktop.getByRole('textbox', { name: 'Secret' }).type(typed);
  await expect(desktop.getByText(`${2 * typed.length} letters`)).toBeVisible();
  await expect(desktop.getByText('Never')).toBeVisible({ timeout: 500 });
});
