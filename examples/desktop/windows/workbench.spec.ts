import { test, expect } from 'everytest';

test.use({ desktopOptions: { app: 'build/Workbench.exe' } });

test('opens a branch of a tree', async ({ desktop }) => {
  const tree = desktop.getByTestId('folders');
  await expect(tree.getByText('Nails')).toHaveCount(0);
  await tree.getByRole('treeitem', { name: 'Iron' }).click();
  await desktop.press('ArrowRight');
  await tree.getByText('Nails').click();
  await expect(desktop.getByTestId('status')).toHaveText('In Nails');
});

test('chooses from a table', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  await desktop.getByText('Tool 2', { exact: true }).first().click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 2');
  await expect(desktop.getByTestId('tools')).toBeFocused();
  await desktop.getByText('Tool 90', { exact: true }).first().click();
  await expect(desktop.getByTestId('status')).toHaveText('Chose Tool 90');
  await desktop.getByRole('columnheader', { name: 'Weight' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Sorted by Weight');
});

test('opens the menu of one row of many', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  await desktop.getByText('Tool 2', { exact: true }).first().click();
  await desktop.getByText('Tool 4', { exact: true }).first().openMenu();
  await desktop.getByRole('menuitem', { name: 'Lend out' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Lent out Tool 4');
});

test('checks a box in one row of many', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Packing' }).click();
  await desktop.getByRole('option', { name: 'Tool 3', exact: true }).click();
  await desktop.press('Space');
  await expect(desktop.getByTestId('status')).toHaveText('Packed Tool 3');
  await expect(desktop.getByRole('option', { name: 'Tool 3', exact: true })).toBeChecked();
  await expect(desktop.getByRole('option', { name: 'Tool 2', exact: true })).not.toBeChecked();
});

test('renames one row of many', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tools' }).click();
  await desktop.getByText('Tool 3', { exact: true }).first().click();
  await desktop.press('F2');
  await desktop.press('Control+a');
  await desktop.type('Saw');
  await desktop.press('Enter');
  await expect(desktop.getByTestId('status')).toHaveText('Renamed Tool 3 to Saw');
});

test('uses radio buttons, a number and a long text', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Inputs' }).click();
  await desktop.getByRole('radio', { name: 'Pine' }).click();
  await expect(desktop.getByRole('radio', { name: 'Pine' })).toBeChecked();
  await expect(desktop.getByRole('radio', { name: 'Oak' })).not.toBeChecked();
  await expect(desktop.getByTestId('status')).toHaveText('Made of pine');
  await desktop.getByTestId('count').getByRole('textbox').fill('7');
  await desktop.press('Enter');
  await expect(desktop.getByTestId('status')).toHaveText('Count 7');
  await desktop.getByTestId('letter').fill('Dear Ada');
  await desktop.getByTestId('letter').press('End');
  await desktop.type(',\nthanks');
  await expect(desktop.getByTestId('letter')).toHaveValue(/Dear Ada,\s+thanks/);
});

test('uses a menu bar and a file dialog of Windows itself', async ({ desktop }) => {
  await desktop.menu('Bench', 'Empty');
  await expect(desktop.getByTestId('status')).toHaveText('Emptied');
  await desktop.menu('Bench', 'Open file…');
  const dialog = desktop.getByRole('dialog', { name: 'Choose a drawing' });
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await expect(desktop.getByTestId('status')).toHaveText('Nothing chosen');
});

test('drags inside a window', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tray' }).click();
  const card = await desktop.getByText('Card', { exact: true }).area();
  const middle = { x: (card.left + card.right) / 2, y: (card.top + card.bottom) / 2 };
  await desktop.drag({ from: middle, to: { x: middle.x + 0.25, y: middle.y } });
  await expect(desktop.getByTestId('status')).toHaveText('Moved Card');
});

test('says when only the real pointer can drop something', async ({ desktop }) => {
  await desktop.getByRole('tab', { name: 'Tray' }).click();
  const parcel = await desktop.getByText('Parcel').area();
  const middle = { x: (parcel.left + parcel.right) / 2, y: (parcel.top + parcel.bottom) / 2 };
  await expect(desktop.drag({ from: middle, to: { x: middle.x + 0.25, y: middle.y } })).rejects.toThrow('only the real pointer can drop');
  await expect(desktop.getByTestId('status')).toHaveText('Sent None');
});
