import fs from 'node:fs';
import { test, expect } from 'everytest';

test('shows the settings', async ({ android }) => {
  await expect(android.getByText('Network & internet')).toBeVisible();
  expect(await android.activity()).toBe('com.android.settings/.Settings');
});

test('scrolls to what is further down', async ({ android }) => {
  await android.getByText('System', { exact: true }).tap();
  await expect(android.getByText(/^Languages?( &|$)/)).toBeVisible();
  await android.press('Back');
  await expect(android.getByText(/^Languages?( &|$)/)).toBeHidden();
});

test('swipes over the screen', async ({ android }) => {
  const first = android.getByText('Network & internet');
  await expect(first).toBeVisible();
  await android.swipe('up');
  await android.swipe('up');
  await expect(first).toBeHidden();
  await android.swipe('down');
  await android.swipe('down');
  await expect(first).toBeVisible();
});

test('searches', async ({ android }) => {
  await android.getByText(/^Search settings/i).first().tap();
  await android.getByRole('textbox').fill('dark theme');
  await expect(android.getByRole('textbox')).toHaveValue('dark theme');
  await android.getByRole('textbox').type(' x');
  await expect(android.getByRole('textbox')).toHaveValue('dark theme x');
  // The keyboard is open, and only covers what is under its keys.
  await android.getByRole('textbox').scrollIntoView();
});

test('switches', async ({ android }) => {
  await android.getByText('Network & internet').tap();
  const airplane = android.getByRole('switch').first();
  await expect(airplane).toBeVisible();
});

test('says what is wrong', async ({ android }) => {
  await expect(expect(android.getByText('Nowhere')).toBeVisible({ timeout: 100 })).rejects.toThrow('nothing on the screen matches');
});

test.describe('evidence', () => {
  test.describe.configure({ mode: 'serial' });
  test.use({ screenshot: 'on', video: 'on' });
  let folder: string;

  test('is left behind', async ({ android }, info) => {
    folder = info.outputDir;
    await expect(android.getByText('Network & internet')).toBeVisible();
  });

  test('can be looked at', () => {
    expect(fs.readFileSync(`${folder}/test-finished-1.png`, 'base64')).toMatch(/^iVBORw0KGgo/);
    expect(fs.readFileSync(`${folder}/video.mp4`, 'base64')).toMatch(/^AAAA..Z0eX/);
  });
});
