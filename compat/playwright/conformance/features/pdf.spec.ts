import { expect, test } from '@playwright/test';
test('pdf', async ({ page }) => {
  await page.setContent('hi');
  expect((await page.pdf()).length).toBeGreaterThan(100);
});
