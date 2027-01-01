import { test, expect } from 'everytest';

// Everything twice: what happens once too often shows as well as what does not happen.
test('menus', async ({ desktop }) => {
  await desktop.menu('Bench', 'Empty');
  await expect(desktop.getByTestId('status')).toHaveText('Emptied');
  await desktop.menu('Bench', 'More', 'Polish');
  await expect(desktop.getByTestId('status')).toHaveText('Polished');
  await desktop.menu('Bench', 'Empty');
  await expect(desktop.getByTestId('status')).toHaveText('Emptied');
});

test('a table', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  await desktop.getByText('Tool 2', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 2');
  await desktop.getByText('Tool 4', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 4');
  await desktop.getByText('Tool 4', { exact: true }).doubleTap();
  await expect(desktop.getByTestId('status')).toHaveText('Opened Tool 4');
});

test('a long list', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  await desktop.getByText('Tool 150', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 150');
  await desktop.getByText('Tool 1', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 1');
});

test('inputs', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Inputs' }).click();
  for (const wood of ['Pine', 'Oak']) {
    await desktop.getByRole('radio', { name: wood }).click();
    await expect(desktop.getByTestId('status')).toHaveText(`Made of ${wood.toLowerCase()}`);
  }
  for (const light of ['on', 'off']) {
    await desktop.getByRole('button', { name: 'Light' }).click();
    await expect(desktop.getByTestId('status')).toHaveText(`Light ${light}`);
  }
  for (const wood of ['Ash', 'Oak']) {
    await desktop.getByRole('combobox', { name: 'Wood' }).click();
    await desktop.getByRole('option', { name: wood }).click();
    await expect(desktop.getByTestId('status')).toHaveText(`Wood ${wood}`);
  }
  for (const count of ['7', '9']) {
    await desktop.getByTestId('count').fill(count);
    await expect(desktop.getByTestId('status')).toHaveText(`Count ${count}`);
  }
});

test('keys', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Inputs' }).click();
  await desktop.getByTestId('letter').click();
  await desktop.type('aab');
  await desktop.press('Backspace');
  await desktop.press('Backspace');
  await desktop.type('é');
  await expect(desktop.getByTestId('letter')).toHaveValue('aé');
});

test('dragging', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tray' }).click();
  const middle = ({ left, top, right, bottom }) => ({ x: (left + right) / 2, y: (top + bottom) / 2 });
  const from = middle(await desktop.getByText('Card').area());
  const to = middle(await desktop.getByText('Drop here').area());
  await desktop.drag({ from, to });
  await expect(desktop.getByTestId('status')).toHaveText('Dropped Card');
  await desktop.menu('Bench', 'Empty');
  await expect(desktop.getByTestId('status')).toHaveText('Emptied');
  await desktop.drag({ from, to });
  await expect(desktop.getByTestId('status')).toHaveText('Dropped Card');
});
