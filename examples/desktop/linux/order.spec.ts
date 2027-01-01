import { writeFileSync } from 'node:fs';
import { test, expect } from 'everytest';

test('orders with controls of Qt', async ({ desktop }) => {
  await desktop.getByRole('textbox', { name: 'Customer' }).fill('Ada');
  await desktop.getByRole('textbox', { name: 'Customer' }).press('End');
  await desktop.type(' B');
  await expect(desktop.getByRole('textbox', { name: 'Customer' })).toHaveValue('Ada B');
  await desktop.getByRole('checkbox', { name: 'Express' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'Express' })).toBeChecked();
  await desktop.getByRole('combobox').click();
  await desktop.getByRole('option', { name: 'Pine' }).click();
  await desktop.getByRole('slider', { name: 'Amount' }).fill('4');
  await desktop.getByRole('button', { name: 'Order' }).click();
  await expect(desktop.getByText('Express: 4 Pine for Ada B')).toBeVisible();
});

test('answers a dialog', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Cancel' }).click();
  await desktop.getByRole('dialog').getByRole('button', { name: 'Yes' }).click();
  await expect(desktop.getByText('Cancelled')).toBeVisible();
});

test('scrolls a list and chooses from a table', async ({ desktop }) => {
  await expect(desktop.getByText('Part 90')).toBeHidden();
  await desktop.getByText('Part 90').scrollIntoView();
  await desktop.getByText('Part 90').click();
  await expect(desktop.getByRole('option', { name: 'Part 90' })).toBeSelected();
  const table = desktop.getByRole('table', { name: 'Prices' });
  await table.getByRole('row').filter({ hasText: 'Pine' }).getByRole('cell').last().click();
  await expect(desktop.getByText('Cell 10')).toBeVisible();
});

test('uses the menu bar, its shortcuts and a file dialog', async ({ desktop }, testInfo) => {
  await desktop.press('Control+r');
  await expect(desktop.getByText('Reset', { exact: true }).last()).toBeVisible();
  const plan = testInfo.outputPath('plan.txt');
  writeFileSync(plan, 'Four legs');
  await desktop.menu('File', 'Attach…');
  const dialog = desktop.getByRole('dialog', { name: 'Choose a plan' });
  await dialog.getByRole('textbox').fill(plan);
  await desktop.press('Enter');
  await expect(desktop.getByText('Attached plan.txt')).toBeVisible();
});
