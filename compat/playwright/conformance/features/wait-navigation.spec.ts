import { expect, test } from '@playwright/test';
test('wait-navigation', async ({ page }) => {
  await page.setContent('<a href="data:text/html,hi">go</a>');
  await page.goto('data:text/html,<a href="about:blank">go</a>');
  const w = page.waitForNavigation();
  await page.click('a');
  await w;
  expect(page.url()).toBe('about:blank');
});
