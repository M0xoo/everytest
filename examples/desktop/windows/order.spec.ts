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

test('has typed only once the busy app has taken it', async ({ desktop }) => {
  const customer = desktop.getByRole('textbox', { name: 'Customer' });
  await customer.fill('Ada');
  await customer.press('End');
  await desktop.getByRole('button', { name: 'Check stock' }).click();
  await desktop.type(' B');
  expect(await customer.inputValue()).toBe('Ada B');
  await desktop.getByRole('button', { name: 'Check stock' }).click();
  await desktop.press('Backspace');
  expect(await customer.inputValue()).toBe('Ada ');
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
});
