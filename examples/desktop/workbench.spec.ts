import { test, expect } from 'everytest';

test.use({ desktopOptions: { app: 'app/build/Workbench.app' } });

test('uses several windows', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'New window' }).click();
  const second = desktop.getByRole('window', { name: 'Second' });
  await second.getByPlaceholder('Second title').fill('Mine');
  await second.getByRole('button', { name: 'Ask' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('The second window asked');
  await second.getByRole('button', { name: 'Close' }).click();
  await expect(second).toBeHidden();
  await expect(desktop.getByRole('window')).toHaveCount(1);
});

test('answers dialogs, which keep the rest from being used', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Ask' }).click();
  await expect(desktop.getByRole('dialog').getByText('Empty the bench?')).toBeVisible();
  await expect(desktop.getByRole('button', { name: 'Warn' }).click({ timeout: 3_000 })).rejects.toThrow('covered by another window');
  await desktop.getByRole('button', { name: 'Empty' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Emptied');
  await desktop.getByRole('button', { name: 'Warn' }).click();
  await desktop.getByRole('dialog').getByRole('button', { name: 'Understood' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Warned');
});

test('sorts a table and chooses from it', async ({ desktop }) => {
  const table = desktop.getByTestId('tools');
  await table.getByText('Tool 2', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 2');
  await expect(table.getByRole('row').filter({ hasText: 'Tool 2' }).first()).toBeSelected();
  await table.getByRole('button', { name: 'Weight' }).click();
  await expect(table.getByRole('row').first()).toContainText('Tool 200');
  await table.getByText('Tool 150', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 150');
});

test('checks a box in one row of many', async ({ desktop }) => {
  await desktop.getByRole('checkbox', { name: 'Pack Tool 3', exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Packed Tool 3');
  await expect(desktop.getByRole('checkbox', { name: 'Pack Tool 3', exact: true })).toBeChecked();
  await expect(desktop.getByRole('checkbox', { name: 'Pack Tool 2', exact: true })).not.toBeChecked();
});

test('opens a branch of a tree', async ({ desktop }) => {
  const tree = desktop.getByTestId('folders');
  await expect(tree.getByText('Nails')).toHaveCount(0);
  await tree.getByRole('button', { name: 'Expand' }).first().click();
  await tree.getByText('Nails').click();
  await expect(desktop.getByTestId('status')).toHaveText('In Nails');
  await tree.getByRole('button', { name: 'Collapse' }).click();
  await expect(tree.getByText('Nails')).toHaveCount(0);
});

test('uses web content', async ({ desktop }) => {
  const page = desktop.getByRole('document');
  await page.getByRole('textbox', { name: 'Customer' }).fill('Ada');
  await page.getByRole('checkbox', { name: 'Express' }).click();
  await expect(page.getByRole('checkbox', { name: 'Express' })).toBeChecked();
  await page.getByRole('button', { name: 'Order' }).click();
  await expect(page.getByText('Ordered for Ada')).toBeVisible();
  await page.getByRole('link', { name: 'More' }).click();
  await expect(page.getByText('Ordered for Ada')).toBeHidden();
  await page.getByRole('textbox', { name: 'Customer' }).type(' B');
  await expect(page.getByRole('textbox', { name: 'Customer' })).toHaveValue('Ada B');
});

test('clicks a field of web content that does something then', async ({ desktop }) => {
  const page = desktop.getByRole('document');
  await page.getByRole('textbox', { name: 'Customer' }).click();
  await expect(page.getByText('Who is it for?')).toBeVisible();
  await desktop.type('Ada');
  await expect(page.getByRole('textbox', { name: 'Customer' })).toHaveValue('Ada');
});

test('copies and pastes without the clipboard of the computer', async ({ desktop }) => {
  await desktop.getByPlaceholder('Copy from here').fill('oak');
  await desktop.press('Meta+a');
  await desktop.press('Meta+c');
  await desktop.getByPlaceholder('Paste here').click();
  await desktop.press('Meta+v');
  await expect(desktop.getByPlaceholder('Paste here')).toHaveValue('oak');
  expect(await desktop.clipboard()).toBe('oak');
});

test('says when a hidden app cannot do something', async ({ desktop }) => {
  await expect(desktop.getByText('Tool 2', { exact: true }).doubleTap()).rejects.toThrow('desktopOptions: { shown: true }');
});
