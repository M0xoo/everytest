import { expect, test } from '@playwright/test';

test('comes from where the test says', async ({ page }) => {
  const seen = async (path: string, referer?: string) => {
    await page.goto(path, { referer });
    return [await page.locator('body').innerText(), await page.evaluate(() => document.referrer)];
  };
  expect(await seen('/api/referer', 'http://from.example/a?b=c')).toEqual(['http://from.example/a?b=c', 'http://from.example/a?b=c']);
  expect(await seen('/api/referer')).toEqual(['none', '']);
});

test('comes from where its headers say', async ({ page }) => {
  await page.setExtraHTTPHeaders({ Referer: 'http://header.example/' });
  await page.goto('/api/referer');
  await expect(page.locator('body')).toHaveText('http://header.example/');
  expect(await page.evaluate(() => document.referrer)).toBe('http://header.example/');
  await page.goto('/api/referer', { referer: 'http://header.example/' });
  await expect(page.goto('/api/referer', { referer: 'http://other.example/' })).rejects.toThrow('"referer" is already specified as extra HTTP header');
});

test('goes through history as far as it is told to', async ({ page }) => {
  await page.goto('/hanging', { waitUntil: 'commit' });
  await page.goto('/form');
  await page.goBack({ waitUntil: 'domcontentloaded', timeout: 2000 });
  await expect(page.locator('h1')).toHaveText('Hanging');
  await page.goForward({ waitUntil: 'commit', timeout: 2000 });
  await expect(page.getByLabel('Name')).toBeVisible();
  await expect(page.goBack({ timeout: 500 })).rejects.toThrow();
});

test('goes to an address of this computer without a protocol', async ({ page }) => {
  await page.goto('localhost:4197/form');
  await expect(page).toHaveURL('http://localhost:4197/form');
});
