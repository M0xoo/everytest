import { test, expect } from 'everytest';

// What macOS keeps from apps that are hidden. The windows are behind the one in front.
test.use({ desktopOptions: { app: 'app/build/Workbench.app', shown: true } });

test('double clicks', async ({ desktop }) => {
  await desktop.getByText('Tool 2', { exact: true }).doubleTap();
  await expect(desktop.getByTestId('status')).toHaveText('Opened Tool 2');
});

test('chooses from a context menu', async ({ desktop }) => {
  await desktop.getByText('Tool 3', { exact: true }).openMenu();
  await desktop.getByRole('menuitem', { name: 'Lend out' }).click();
  await expect(desktop.getByTestId('status')).toContainText('Lent out');
});

test('drags from one view to another', async ({ desktop }) => {
  const from = await desktop.getByText('Card').area();
  const to = await desktop.getByText('Tray').area();
  await desktop.drag({ from: { x: from.left + 0.002, y: (from.top + from.bottom) / 2 }, to: { x: to.left + 0.004, y: to.bottom + 0.012 }, duration: 600 });
  await expect(desktop.getByTestId('status')).toHaveText('Dropped Card');
});
