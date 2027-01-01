import { expect, test } from '@playwright/test';
test.use({ video: 'on' });
test('video', async ({ page }) => {
  await page.goto('data:text/html,hi');
  expect(page.video()).not.toBeNull();
});
