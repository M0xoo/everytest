import { test, expect } from 'everytest';

test('writes a note', async ({ desktop }) => {
  await expect(desktop.getByRole('button', { name: 'Add' })).toBeDisabled();
  await desktop.getByPlaceholder('Title').fill('Buy milk');
  await expect(desktop.getByTestId('title')).toHaveValue('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('Buy milk')).toBeVisible();
  await expect(desktop.getByTestId('title')).toHaveValue('');
  await expect(desktop.getByTestId('summary')).toContainText('1 notes');
});

test('types and presses keys', async ({ desktop }) => {
  await desktop.getByTestId('title').type('Héllo, wörld!');
  await desktop.press('Backspace');
  await expect(desktop.getByTestId('title')).toHaveValue('Héllo, wörld');
  await desktop.press('Meta+a');
  await desktop.type('new');
  await expect(desktop.getByTestId('title')).toHaveValue('new');
});

test('checks, chooses and slides', async ({ desktop }) => {
  await desktop.getByRole('checkbox', { name: 'Pinned' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'Pinned' })).toBeChecked();
  await desktop.getByRole('combobox').click();
  await desktop.getByRole('menuitem', { name: 'Blue' }).click();
  await expect(desktop.getByTestId('summary')).toHaveText('0 notes, blue, size 12');
  await desktop.getByRole('slider').fill('20');
  await expect(desktop.getByTestId('summary')).toHaveText('0 notes, blue, size 20');
  await desktop.getByTestId('title').fill('Important');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('📌 Important')).toBeVisible();
});

test('uses the menu bar and its shortcuts', async ({ desktop }) => {
  await desktop.getByTestId('title').fill('Old');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await desktop.menu('Edit', 'Delete All…');
  await desktop.getByRole('button', { name: 'Cancel' }).click();
  await expect(desktop.getByText('Delete all notes?')).toBeHidden();
  await expect(desktop.getByText('Old')).toBeVisible();
  await desktop.press('Meta+d');
  await desktop.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(desktop.getByText('Old')).toBeHidden();
  await expect(desktop.menu('Edit', 'Paste')).rejects.toThrow('the menu has no "Paste"; it has "Select All", "Delete All…"');
});

test('scrolls to what is further down', async ({ desktop }) => {
  await expect(desktop.getByText('Idea 39')).toBeHidden();
  await desktop.getByText('Idea 39').scrollIntoView();
  await expect(desktop.getByText('Idea 39')).toBeVisible();
  await expect(desktop.getByText('Idea 1', { exact: true })).toBeHidden();
});

test('starts over, tells what it wrote and has its picture taken', async ({ desktop }) => {
  await desktop.getByTestId('title').fill('Gone soon');
  await desktop.launch();
  await expect(desktop.getByTestId('title')).toHaveValue('');
  expect(await desktop.logs()).toContain('Notes is ready');
  const picture = Buffer.from(await desktop.screenshot({ path: '.everytest/notes.png' }), 'base64');
  // the header of a PNG has its size: that of the window, and not of one that is never shown
  const [width, height] = [picture.readUInt32BE(16), picture.readUInt32BE(20)];
  expect(height / width).toBeCloseTo(512 / 420, 1);
});

test('notices a crash', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Crash' }).click();
  await expect(expect(desktop.getByText('Color')).toBeHidden()).rejects.toThrow('The app crashed with signal 5');
});
