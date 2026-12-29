import { test, expect } from 'everytest';

// Comes with Windows Server; Windows 11 has another one. Nothing is saved.
test.use({ desktopOptions: { app: 'C:/Windows/System32/notepad.exe' } });

test('writes in Notepad', async ({ desktop }) => {
  const page = desktop.getByRole('textbox');
  await page.fill('first line');
  await page.press('End');
  await page.type('\nsecond line');
  await expect(page).toHaveValue(/first line\s+second line/);
  await desktop.menu('Edit', 'Select All');
  await desktop.press('Delete');
  await expect(page).toHaveValue('');
});

test('answers a dialog of Notepad', async ({ desktop }) => {
  await desktop.getByRole('textbox').fill('one two three');
  await desktop.menu('Edit', 'Replace...');
  const dialog = desktop.getByRole('dialog', { name: 'Replace' });
  await dialog.getByRole('textbox', { name: 'Find what:' }).fill('two');
  await dialog.getByRole('textbox', { name: 'Replace with:' }).fill('2');
  await dialog.getByRole('button', { name: 'Replace All' }).click();
  await expect(desktop.getByRole('textbox', { name: 'Text Editor' })).toHaveValue('one 2 three');
});
