import { test, expect } from '@playwright/test';

test.use({ launchOptions: { args: ['--js-flags=--expose-gc'] } });

test('starts the browser with arguments', async ({ page }) => {
  await page.goto('/');
  expect(await page.evaluate(() => 'gc' in window)).toBe(true);
});

test('has them in every context', async ({ browser }) => {
  const context = await browser.newContext();
  const page = await context.newPage();
  expect(await page.evaluate(() => 'gc' in window)).toBe(true);
  await context.close();
});
