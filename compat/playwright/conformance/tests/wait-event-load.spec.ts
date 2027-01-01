import { expect, test } from '@playwright/test';
test('wait-event-load', async ({ page }) => {
  const w = page.waitForEvent('load');
  await page.goto('data:text/html,hi');
  await w;
});
