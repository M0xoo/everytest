import { expect, test } from 'everytest';

test('shows the settings', async ({ android }) => {
  await expect(android.getByText('Network & internet', { exact: true })).toBeVisible();
  expect(await android.activity()).toBe('com.android.settings/.Settings');
});

test('scrolls to what is further down', async ({ android }) => {
  await android.getByText('System', { exact: true }).tap();
  await expect(android.getByText('Date & time', { exact: true })).toBeVisible();
});

test('searches', async ({ android }) => {
  await android.getByText(/^Search settings/i).first().tap();
  await android.getByRole('textbox').fill('dark theme');
  await expect(android.getByRole('textbox')).toHaveValue('dark theme');
});

test('comes back from a screen', async ({ android }) => {
  await android.getByText('Network & internet', { exact: true }).tap();
  await expect(android.getByText('Airplane mode', { exact: true })).toBeVisible();
  await android.press('Back');
  await expect(android.getByText('Airplane mode', { exact: true })).toBeHidden();
});

test('finds a switch', async ({ android }) => {
  await android.getByText('Network & internet', { exact: true }).tap();
  await expect(android.getByRole('switch').first()).toBeVisible();
});
