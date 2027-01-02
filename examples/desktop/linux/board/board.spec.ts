import { test, expect } from 'everytest';

// On a Mac, what opens is a menu.
const choice = process.platform === 'darwin' ? 'menuitem' : 'option';

test('fills a page in a web view', async ({ desktop }) => {
  await desktop.getByRole('textbox', { name: 'Name' }).fill('Ada');
  await desktop.getByRole('combobox', { name: 'Team' }).click();
  await desktop.getByRole(choice, { name: 'Research' }).click();
  await desktop.getByRole('slider', { name: 'Size' }).fill('7');
  await desktop.getByRole('checkbox', { name: 'News' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'News' })).toBeChecked();
  await desktop.getByRole('button', { name: 'Join' }).click();
  await expect(desktop.getByText('Welcome to the board, Ada: Research, 7, with news')).toBeVisible();
});

test('scrolls a list of the page', async ({ desktop }) => {
  await desktop.getByText('Topic 30', { exact: true }).click();
  await expect(desktop.getByText('Reading topic 30')).toBeVisible();
  await expect(desktop.getByRole('list', { name: 'Topics' }).getByRole('listitem').filter({ hasText: 'Topic 30' })).toBeVisible();
});

test('clicks a field that does something then', async ({ desktop }) => {
  await desktop.getByRole('textbox', { name: 'Name' }).click();
  await expect(desktop.getByText('Your first name will do')).toBeVisible();
  await desktop.type('Ada');
  await expect(desktop.getByRole('textbox', { name: 'Name' })).toHaveValue('Ada');
});

test('answers a dialog of the page', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Leave' }).click();
  await desktop.getByRole('dialog').getByRole('button', { name: 'Leave now' }).click();
  await expect(desktop.getByText('You left')).toBeVisible();
  expect(await desktop.logs()).toContain('Board is ready');
});
