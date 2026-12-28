import { expect, test } from '@playwright/test';
test('wait-url-fn', async ({ page }) => {
  await page.goto('about:blank');
  await page.waitForURL((url) => url.protocol === 'about:');
});
