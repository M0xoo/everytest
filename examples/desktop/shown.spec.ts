import { test, expect } from 'everytest';

// What macOS keeps from apps that are hidden. Another app stays in front.
test.use({ desktopOptions: { app: 'app/build/Workbench.app', shown: true } });

test('double clicks', async ({ desktop }) => {
  await desktop.getByText('Tool 2', { exact: true }).doubleTap();
  await expect(desktop.getByTestId('status')).toHaveText('Opened Tool 2');
});

test('chooses from a context menu', async ({ desktop }) => {
  for (const tool of ['Tool 3', 'Tool 2']) {
    await desktop.getByText(tool, { exact: true }).openMenu();
    await desktop.getByRole('menuitem', { name: 'Lend out' }).click();
    // A click is done when the app has done it, so this does not wait.
    expect(await desktop.getByTestId('status').textContent()).toBe(`Lent out ${tool}`);
  }
});

test('renames one of many', async ({ desktop }) => {
  await desktop.getByText('Tool 3', { exact: true }).openMenu();
  await desktop.getByRole('menuitem', { name: 'Rename' }).click();
  await desktop.press('Meta+a');
  await desktop.type('Saw');
  await desktop.press('Enter');
  await expect(desktop.getByTestId('status')).toHaveText('Renamed Tool 3 to Saw');
  await expect(desktop.getByTestId('tools').getByRole('row').nth(2)).toContainText('Saw');
});

test('drags to one place and then to another', async ({ desktop }) => {
  const card = await desktop.getByText('Card', { exact: true }).area();
  const from = { x: card.left + 0.002, y: (card.top + card.bottom) / 2 };
  for (const [name, said] of [['Tray', 'Dropped Card into Tray'], ['Bin', 'Dropped Card into Bin'], ['Bin', 'Dropped Card into Bin, 2 drops']]) {
    const to = await desktop.getByText(name, { exact: true }).area();
    await desktop.drag({ from, to: { x: to.left + 0.004, y: to.bottom + 0.012 }, duration: 600 });
    await expect(desktop.getByTestId('status')).toHaveText(said);
  }
});

test('drags over a text to choose it', async ({ desktop }) => {
  const field = desktop.getByPlaceholder('Copy from here');
  await field.fill('Hammer');
  const { left, right, top, bottom } = await field.area();
  const y = (top + bottom) / 2;
  await desktop.drag({ from: { x: right - 0.005, y }, to: { x: left + 0.002, y }, duration: 300 });
  await desktop.type('Saw');
  await expect(field).toHaveValue('Saw');
});
