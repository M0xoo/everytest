import { expect, test } from '@playwright/test';
test('aria-snapshot', async ({ page }) => {
  await page.setContent('<h1>T</h1>');
  expect(await page.locator('body').ariaSnapshot()).toBe('- heading "T" [level=1]');
});
