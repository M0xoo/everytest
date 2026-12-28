import { test, expect } from 'everytest';

test('uses a menu', async ({ desktop }) => {
  await desktop.menu('Bench', 'Empty');
  await expect(desktop.getByTestId('status')).toHaveText('Emptied');
});

test('chooses from a table', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  await desktop.getByText('Tool 2', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 2');
});

test('uses inputs', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Inputs' }).click();
  await desktop.getByRole('radio', { name: 'Pine' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Made of pine');
  await desktop.getByRole('button', { name: 'Light' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Light on');
});

test('writes a letter', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Inputs' }).click();
  await desktop.getByTestId('letter').click();
  await desktop.type('Dear Ada, thanks for the chair');
  await expect(desktop.getByTestId('letter')).toHaveValue('Dear Ada, thanks for the chair');
});
