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
  const takes = async (act: () => Promise<void>) => {
    await desktop.getByRole('button', { name: 'Check stock' }).click();
    const began = Date.now();
    await act();
    return Date.now() - began;
  };
  expect(await takes(() => desktop.type(' B'))).toBeGreaterThan(1000);
  await expect(customer).toHaveValue('Ada B');
  expect(await takes(() => desktop.press('Backspace'))).toBeGreaterThan(1000);
  await expect(customer).toHaveValue('Ada ');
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

test.describe('an app that does not rest', () => {
  test.use({ desktopOptions: { app: 'build/Order.exe', args: ['--restless'] } });

  test('has done one click before the next', async ({ desktop }) => {
    const customer = desktop.getByRole('textbox', { name: 'Customer' });
    await customer.fill('Ada');
    await customer.press('End');
    await desktop.getByRole('button', { name: 'Order' }).click();
    await desktop.getByRole('checkbox', { name: 'Express' }).click();
    await expect(desktop.getByRole('checkbox', { name: 'Express' })).toBeChecked();
    await expect(desktop.getByTestId('status')).toHaveText('1 Oak for Ada');
  });
});
