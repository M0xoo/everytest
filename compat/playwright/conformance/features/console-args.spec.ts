import { expect, test } from '@playwright/test';
test('console-args', async ({ page }) => {
  const w = page.waitForEvent('console');
  await page.evaluate(() => console.log('a', { b: 1 }));
  const m = await w;
  expect(await m.args()[1].jsonValue()).toEqual({ b: 1 });
  expect(m.location()).toBeTruthy();
});
