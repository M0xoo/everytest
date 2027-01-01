import { test, expect } from 'everytest';

test('chooses from the menu of a button', async ({ desktop }) => {
  console.log(`MENU opens ${Date.now()}`);
  await desktop.getByRole('combobox').click();
  await desktop.getByRole('menuitem', { name: 'Blue' }).click();
  await expect(desktop.getByRole('menuitem', { name: 'Blue' })).toBeHidden();
  console.log(`MENU closed ${Date.now()}`);
  await expect(desktop.getByTestId('summary')).toHaveText('0 notes, blue, size 12');
  await desktop.getByRole('checkbox', { name: 'Pinned' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'Pinned' })).toBeChecked();
});
