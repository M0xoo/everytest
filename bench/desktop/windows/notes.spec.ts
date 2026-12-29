import { test, expect } from 'everytest';

// The steps of ../notes.spec.ts on the sample app for Windows, where a list opens instead of a menu and OK deletes.

test('writes a note', async ({ desktop }) => {
  await desktop.getByTestId('title').fill('Buy milk');
  await expect(desktop.getByTestId('title')).toHaveValue('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('Buy milk')).toBeVisible();
  await expect(desktop.getByTestId('summary')).toHaveText('1 notes, yellow, size 12');
});

test('pins a note', async ({ desktop }) => {
  await desktop.getByRole('checkbox', { name: 'Pinned' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'Pinned' })).toBeChecked();
  await desktop.getByTestId('title').fill('Important');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('📌 Important')).toBeVisible();
});

test('chooses a color', async ({ desktop }) => {
  await desktop.getByRole('combobox').click();
  await desktop.getByRole('option', { name: 'Blue' }).click();
  await expect(desktop.getByTestId('summary')).toHaveText('0 notes, blue, size 12');
});

test('deletes all from the menu bar', async ({ desktop }) => {
  await desktop.getByTestId('title').fill('Old');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('Old')).toBeVisible();
  await desktop.menu('Edit', 'Delete All…');
  await desktop.getByRole('button', { name: 'OK', exact: true }).click();
  await expect(desktop.getByText('Old')).toBeHidden();
});

test('must fail: a wrong count', async ({ desktop }) => {
  await desktop.getByTestId('title').fill('One');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByTestId('summary')).toHaveText('2 notes, yellow, size 12');
});

test('must fail: a button that is not there', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Archive' }).click();
});
