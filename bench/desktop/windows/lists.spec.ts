import { test, expect } from 'everytest';

test.describe('a table of 200 rows', () => {
  test.use({ desktopOptions: { app: '../../../examples/desktop/windows/build/Workbench.exe' } });

  test('long: chooses from a table', async ({ desktop }) => {
    await desktop.getByRole('tab', { name: 'Tools' }).click();
    await desktop.getByText('Tool 2', { exact: true }).first().click();
    await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 2');
    await desktop.getByText('Tool 150', { exact: true }).first().click();
    await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 150');
    await desktop.getByRole('columnheader', { name: 'Weight' }).click();
    await expect(desktop.getByTestId('status')).toHaveText('Sorted by Weight');
  });
});

test.describe('a list that only makes what can be seen', () => {
  test.use({ actionTimeout: 0, desktopOptions: { app: '../../../examples/desktop/windows/build/Order.exe' } });

  test('long: scrolls a list', async ({ desktop }) => {
    await desktop.getByText('Part 90').scrollIntoView();
    await desktop.getByText('Part 90').click();
    await expect(desktop.getByRole('option', { name: 'Part 90' })).toBeSelected();
  });
});
