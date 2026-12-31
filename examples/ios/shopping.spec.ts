import fs from 'node:fs';
import { test, expect } from 'everytest';

test('adds something and keeps it', async ({ ios }) => {
  await expect(ios.getByRole('button', { name: 'Add' })).toBeDisabled();
  await ios.getByPlaceholder('What to buy').fill("The crème brûlée isn't here");
  await ios.getByPlaceholder('What to buy').fill('Milk & teh bread. ok');
  await ios.getByRole('button', { name: 'Add' }).tap();
  await expect(ios.getByText('Milk & teh bread. ok')).toBeVisible();
  await expect(ios.getByPlaceholder('What to buy')).toHaveValue('');
  await ios.launch();
  await expect(ios.getByText('Milk & teh bread. ok')).toBeVisible();
});

test('begins with nothing', async ({ ios }) => {
  await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();
  await expect(ios.getByText('Milk')).toHaveCount(0);
});

test('marks what is urgent', async ({ ios }) => {
  const urgent = ios.getByRole('switch', { name: 'Urgent' });
  await expect(urgent).not.toBeChecked();
  await urgent.tap();
  await expect(urgent).toBeChecked();
  await ios.getByPlaceholder('What to buy').fill('Eggs');
  await ios.getByRole('button', { name: 'Add' }).tap();
  await expect(ios.getByText('Eggs!')).toBeVisible();
});

test('ends writing with Enter', async ({ ios }) => {
  const field = ios.getByPlaceholder('What to buy');
  await field.fill('Eggs');
  await expect(field).toBeFocused();
  await field.press('Enter');
  await expect(field).not.toBeFocused();
  await expect(field).toHaveValue('Eggs');
});

test('scrolls to what is further down', async ({ ios }) => {
  await ios.getByPlaceholder('What to buy').tap();
  // Lists only have the rows that are near.
  await ios.getByTestId('idea').scrollIntoView();
  await ios.getByTestId('idea').tap();
  await expect(ios.getByTestId('idea')).toBeFocused();
});

test('opens links', async ({ ios }) => {
  await ios.openUrl('shopping://list');
  await expect(ios.getByText('Opened list')).toBeVisible();
  await ios.stop();
  await ios.openUrl('shopping://basket');
  await expect(ios.getByText('Opened basket')).toBeVisible();
});

test('turns and gets dark', async ({ ios }) => {
  const before = await ios.screenshot();
  await ios.setColorScheme('dark');
  await expect.poll(async () => (await ios.screenshot()) === before).toBe(false);
  await ios.setOrientation('landscape');
  await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();
  await ios.setOrientation('portrait');
  await ios.setColorScheme('light');
});

test('has all permissions', async ({ ios }) => {
  await ios.getByRole('button', { name: 'Keep a receipt' }).tap();
  await expect(ios.getByText('Camera yes, photos yes')).toBeVisible();
});

test.describe('not started', () => {
  test.use({ iosOptions: { app: 'app/build/Shopping.app', waits: true } });

  test('leaves its permissions unused', async ({ ios }) => {
    expect(await ios.colorScheme()).toBe('light');
  });

  test('loses its permissions unused', async ({ ios }) => {
    await ios.allow('org.everytest.shopping', { camera: 'deny', photos: 'deny' });
  });

  test('has what another test took from it', async ({ ios }) => {
    await ios.launch();
    await ios.getByRole('button', { name: 'Keep a receipt' }).tap();
    await expect(ios.getByText('Camera yes, photos yes')).toBeVisible();
  });
});

test.describe('asked for permissions', () => {
  test.use({ iosOptions: { app: 'app/build/Shopping.app', askPermissions: true } });

  test('has none of what it did not use', async ({ ios }) => {
    await ios.getByRole('button', { name: 'Keep a receipt' }).tap();
    await expect(ios.getByRole('dialog')).toContainText('To take a picture of a receipt.');
  });

  test('answers the system', async ({ ios }) => {
    await ios.getByRole('button', { name: 'Shops nearby' }).tap();
    await expect(ios.getByRole('dialog')).toContainText('To find shops.');
    await ios.getByRole('button', { name: 'Allow Once' }).tap();
    await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();
  });

  test('has none of what an earlier test was given', async ({ ios }) => {
    await ios.getByRole('button', { name: 'Keep a receipt' }).tap();
    await expect(ios.getByRole('dialog')).toContainText('To take a picture of a receipt.');
  });
});

test.describe('evidence', () => {
  test.describe.configure({ mode: 'serial' });
  test.use({ screenshot: 'on', video: 'on' });
  let folder: string;

  test('is left behind', async ({ ios }, info) => {
    folder = info.outputDir;
    await expect(ios.getByRole('heading', { name: 'Shopping' })).toBeVisible();
  });

  test('can be looked at', () => {
    expect(fs.readFileSync(`${folder}/test-finished-1.png`, 'base64')).toMatch(/^iVBORw0KGgo/);
    expect(fs.readFileSync(`${folder}/video.mp4`, 'base64')).toMatch(/^AAAA..Z0eX/);
  });
});
