import { expect, test } from '@playwright/test';
test('expose-function', async ({ page }) => {
  await page.exposeFunction('add', (a: number, b: number) => a + b);
  await page.setContent('<b></b>');
  expect(await page.evaluate(() => (window as any).add(2, 3))).toBe(5);
});
