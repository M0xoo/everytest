import { expect, test } from '@playwright/test';
test('wait-url-fn', async ({ page }) => {
  await page.goto('about:blank');
  await page.waitForURL((url) => url.protocol === 'about:');
});

test('an address that comes later, or never', async ({ page }) => {
  await page.goto('/form');
  await page.evaluate(() => setTimeout(() => (location.hash = 'there'), 50));
  await page.waitForURL((url) => url.hash === '#there');
  await expect(page.waitForURL((url) => url.hash === '#never', { timeout: 100 })).rejects.toThrow(/Timeout|within/);
});
