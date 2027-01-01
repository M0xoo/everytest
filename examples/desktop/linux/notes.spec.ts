import fs from 'node:fs';
import { test, expect } from 'everytest';

test('writes a note', async ({ desktop }) => {
  await expect(desktop.getByRole('button', { name: 'Add' })).toBeDisabled();
  await desktop.getByPlaceholder('Title').fill('Buy milk');
  await expect(desktop.getByRole('textbox', { name: 'Title' })).toHaveValue('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('Buy milk')).toBeVisible();
  await expect(desktop.getByPlaceholder('Title')).toHaveValue('');
  await expect(desktop.getByText('1 notes')).toBeVisible();
});

test('types and presses keys', async ({ desktop }) => {
  const title = desktop.getByPlaceholder('Title');
  await title.type('Héllo, wörld! 📌?');
  await desktop.press('Backspace');
  await expect(title).toHaveValue('Héllo, wörld! 📌');
  await desktop.press('Control+a');
  await desktop.type('new');
  await expect(title).toHaveValue('new');
  await desktop.press('Shift+Home');
  await desktop.type('N');
  await expect(title).toHaveValue('N');
});

test('checks, chooses and slides', async ({ desktop }) => {
  await desktop.getByRole('checkbox', { name: 'Pinned' }).click();
  await expect(desktop.getByRole('checkbox', { name: 'Pinned' })).toBeChecked();
  await desktop.getByRole('combobox').click();
  await desktop.getByRole('option', { name: 'Blue' }).click();
  await expect(desktop.getByText('0 notes, blue, size 12')).toBeVisible();
  await desktop.getByRole('slider').fill('20');
  await expect(desktop.getByText('0 notes, blue, size 20')).toBeVisible();
  await desktop.getByPlaceholder('Title').fill('Important');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByText('📌 Important')).toBeVisible();
});

test('uses the menu bar and its shortcuts', async ({ desktop }) => {
  await desktop.getByPlaceholder('Title').fill('Old');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await desktop.menu('Edit', 'Delete All…');
  await expect(desktop.getByRole('dialog').getByText('Delete all notes?')).toBeVisible();
  await expect(desktop.getByRole('button', { name: 'Crash' }).click({ timeout: 300 })).rejects.toThrow('covered by another window');
  await desktop.getByRole('button', { name: 'Cancel' }).click();
  await expect(desktop.getByText('Delete all notes?')).toBeHidden();
  await expect(desktop.getByText('Old')).toBeVisible();
  await desktop.press('Control+d');
  await desktop.getByRole('button', { name: 'Delete', exact: true }).click();
  await expect(desktop.getByText('Old')).toBeHidden();
});

test.describe('without patience', () => {
  test.use({ actionTimeout: 500 });

  test('says what a menu does not have', async ({ desktop }) => {
    await expect(desktop.menu('Edit', 'Paste')).rejects.toThrow('the menu has no "Paste"; it has "Select All", "Delete All…", "Undo"');
    await expect(desktop.menu('Edit', 'Undo')).rejects.toThrow('this menu item is disabled');
  });
});

test('scrolls to what is further down', async ({ desktop }) => {
  await expect(desktop.getByText('Idea 79')).toBeHidden();
  await desktop.getByText('Idea 79').scrollIntoView();
  await expect(desktop.getByText('Idea 79')).toBeVisible();
  await expect(desktop.getByText('Idea 1', { exact: true })).toBeHidden();
});

test('uses several windows', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'New window' }).click();
  const second = desktop.getByRole('window', { name: 'Second' });
  await second.getByRole('textbox', { name: 'Name' }).fill('me');
  await second.getByRole('button', { name: 'Ask' }).click();
  await expect(desktop.getByText('The second window asked for me')).toBeVisible();
  await desktop.press('Alt+F4');
  await expect(second).toBeHidden();
  await expect(desktop.getByRole('window')).toHaveCount(1);
});

test('has a clipboard of its own', async ({ desktop }) => {
  const title = desktop.getByPlaceholder('Title');
  await title.fill('oak');
  await desktop.press('Control+a');
  await desktop.press('Control+x');
  await expect(title).toHaveValue('');
  expect(await desktop.clipboard()).toBe('oak');
  await desktop.press('Control+v');
  await desktop.press('Control+v');
  await expect(title).toHaveValue('oakoak');
  await desktop.setClipboard(' tree');
  await desktop.press('Control+v');
  await expect(title).toHaveValue('oakoak tree');
});

test('double clicks and opens a context menu', async ({ desktop }) => {
  await desktop.getByText('Idea 3', { exact: true }).doubleTap();
  await expect(desktop.getByText('Opened Idea 3')).toBeVisible();
  await desktop.getByText('Idea 5', { exact: true }).openMenu();
  await desktop.getByRole('menuitem', { name: 'Copy note' }).click();
  await expect(desktop.getByText('Copied Idea 5')).toBeVisible();
});

test('starts over, tells what it wrote and has its picture taken', async ({ desktop }, testInfo) => {
  await desktop.getByPlaceholder('Title').fill('Gone soon');
  await desktop.launch();
  await expect(desktop.getByPlaceholder('Title')).toHaveValue('');
  expect(await desktop.logs()).toContain('Notes is ready');
  const picture = await desktop.screenshot({ path: testInfo.outputPath('notes.png') });
  expect(picture.length).toBeGreaterThan(5000);
});

test('films a part of a test, even while the app starts over', async ({ desktop }, info) => {
  await desktop.startRecording();
  await desktop.getByPlaceholder('Title').fill('Filmed');
  await desktop.launch();
  await desktop.getByPlaceholder('Title').fill('Filmed again');
  const video = await desktop.stopRecording({ path: info.outputPath('part') });
  expect(video).toBe(info.outputPath('part.webm'));
  expect(fs.readFileSync(video, 'base64')).toMatch(/^GkXfo/);
  await expect(desktop.stopRecording({ path: info.outputPath('part-2') })).rejects.toThrow('nothing is recorded');
});

test.describe('evidence', () => {
  test.describe.configure({ mode: 'serial' });
  test.use({ screenshot: 'on', video: 'on' });
  let folder: string;

  test('is left behind', async ({ desktop }, info) => {
    folder = info.outputDir;
    await desktop.getByPlaceholder('Title').fill('Evidence');
    await desktop.stop();
    await desktop.launch();
    await expect(desktop.getByPlaceholder('Title')).toHaveValue('');
  });

  test('can be looked at', () => {
    expect(fs.readFileSync(`${folder}/test-finished-1.png`, 'base64')).toMatch(/^iVBORw0KGgo/);
    expect(fs.readFileSync(`${folder}/video.webm`, 'base64')).toMatch(/^GkXfo/);
  });
});

test('notices a crash', async ({ desktop }) => {
  await desktop.getByRole('button', { name: 'Crash' }).click();
  await expect(expect(desktop.getByText('Ready')).toBeHidden()).rejects.toThrow('The app crashed with signal 6');
});
