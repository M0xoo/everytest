import { writeFileSync } from 'node:fs';
import { test, expect } from 'everytest';

test('opens a branch of a tree', async ({ desktop }) => {
  const tree = desktop.getByTestId('folders');
  await expect(tree.getByText('Nails')).toHaveCount(0);
  await tree.getByRole('treeitem', { name: 'Iron' }).click();
  await desktop.press('Shift+ArrowRight');
  await tree.getByText('Nails').click();
  await expect(desktop.getByTestId('status')).toHaveText('In Nails');
});

test('chooses from a table', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  const table = desktop.getByTestId('tools');
  await table.getByText('Tool 2', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 2');
  await expect(table.getByRole('row').filter({ hasText: 'Tool 2 2 g' })).toBeSelected();
  await table.getByText('Tool 150', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 150');
  await table.getByText('Tool 150', { exact: true }).doubleTap();
  await expect(desktop.getByTestId('status')).toHaveText('Opened Tool 150');
  await table.getByRole('columnheader', { name: 'Weight' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Sorted by Weight');
});

test('chooses from a context menu', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  await desktop.getByText('Tool 2', { exact: true }).click();
  await desktop.getByText('Tool 3', { exact: true }).openMenu();
  await desktop.getByRole('menuitem', { name: 'Lend out' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Lent out Tool 3');
});

test('ticks and changes one row among many', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  const table = desktop.getByTestId('tools');
  for (const tool of [3, 7]) {
    await table.getByRole('row').filter({ hasText: `Tool ${tool} ${tool} g` }).getByRole('cell').last().click();
  }
  await expect(desktop.getByTestId('packed')).toHaveText('Packed Tool 3, Tool 7');
  await table.getByText('5 g', { exact: true }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 5');
  await table.getByText('5 g', { exact: true }).click();
  await desktop.type('9 kg');
  await desktop.press('Enter');
  await expect(desktop.getByTestId('status')).toHaveText('Tool 5 weighs 9 kg');
});

test('uses all kinds of inputs', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Inputs' }).click();
  await desktop.getByRole('radio', { name: 'Pine' }).click();
  await expect(desktop.getByRole('radio', { name: 'Pine' })).toBeChecked();
  await expect(desktop.getByRole('radio', { name: 'Oak' })).not.toBeChecked();
  await expect(desktop.getByTestId('status')).toHaveText('Made of pine');
  await desktop.getByTestId('count').fill('7');
  await expect(desktop.getByTestId('status')).toHaveText('Count 7');
  await desktop.getByRole('combobox', { name: 'Wood' }).click();
  await desktop.getByRole('option', { name: 'Ash' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Wood Ash');
  await desktop.getByRole('button', { name: 'Light' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Light on');
  await desktop.getByRole('textbox', { name: 'Secret' }).fill('swordfish');
  await expect(desktop.getByRole('textbox', { name: 'Secret' })).toHaveValue('');
  await desktop.getByTestId('letter').fill('Dear Ada');
  await desktop.getByTestId('letter').press('Control+End');
  await desktop.type(',\nthanks');
  await expect(desktop.getByTestId('letter')).toHaveValue('Dear Ada,\nthanks');
});

test('uses menus in menus, and a file dialog', async ({ desktop }, testInfo) => {
  await desktop.menu('Bench', 'Empty');
  await expect(desktop.getByTestId('status')).toHaveText('Emptied');
  await desktop.menu('Bench', 'More', 'Polish');
  await expect(desktop.getByTestId('status')).toHaveText('Polished');
  await desktop.menu('Bench', 'Open file…');
  const dialog = desktop.getByRole('dialog', { name: 'Choose a drawing' });
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Nothing chosen');

  const drawing = testInfo.outputPath('chair.svg');
  writeFileSync(drawing, '<svg/>');
  await desktop.menu('Bench', 'Open file…');
  await expect(dialog).toBeVisible();
  // The first key opens the field that takes the rest.
  await desktop.type('/');
  await dialog.getByRole('textbox').fill(drawing);
  await desktop.press('Enter');
  await expect(desktop.getByTestId('status')).toHaveText('Opened chair.svg');
});

test('drags something from one place to another', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tray' }).click();
  const card = await desktop.getByText('Card').area();
  const tray = await desktop.getByText('Drop here').area();
  const middle = (area: typeof card) => ({ x: (area.left + area.right) / 2, y: (area.top + area.bottom) / 2 });
  await desktop.drag({ from: middle(card), to: middle(tray) });
  await expect(desktop.getByTestId('status')).toHaveText('Dropped Card');
});
