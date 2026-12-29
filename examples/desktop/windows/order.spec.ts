import { test, expect } from 'everytest';

test.use({ desktopOptions: { app: 'build/Order.exe' } });

test('orders with controls that WPF draws', async ({ desktop }) => {
  await desktop.getByRole('textbox', { name: 'Customer' }).fill('Ada');
  await desktop.getByRole('textbox', { name: 'Customer' }).press('End');
  await desktop.type(' B');
  await expect(desktop.getByRole('textbox', { name: 'Customer' })).toHaveValue('Ada B');
  await desktop.getByRole('checkbox', { name: 'Express' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'Express' })).toBeChecked();
  await desktop.getByRole('combobox', { name: 'Wood' }).click();
  await desktop.getByRole('option', { name: 'Pine' }).click();
  await desktop.getByRole('slider', { name: 'Amount' }).fill('4');
  await desktop.getByRole('button', { name: 'Order' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Express: 4 Pine for Ada B');
});

test('answers a dialog of WPF', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Cancel' }).click();
  await desktop.getByRole('dialog').getByRole('button', { name: 'Yes' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Cancelled');
});

test('scrolls a list that only makes what can be seen', async ({ desktop }) => {
  await expect(desktop.getByText('Part 90')).toBeHidden();
  await desktop.getByText('Part 90').scrollIntoView();
  await desktop.getByText('Part 90').click();
  await expect(desktop.getByRole('option', { name: 'Part 90' })).toBeSelected();
  await desktop.press('ArrowDown');
  await expect(desktop.getByRole('option', { name: 'Part 91' })).toBeSelected();
});
