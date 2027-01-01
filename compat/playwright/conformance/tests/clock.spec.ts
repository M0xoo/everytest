import { expect, test } from '@playwright/test';
test('clock', async ({ page }) => {
  await page.clock.install({ time: new Date('2024-02-02T08:00:00') });
  await page.goto('about:blank');
  await page.clock.pauseAt(new Date('2024-02-02T10:00:00'));
  expect(await page.evaluate(() => new Date().getHours())).toBe(10);
  await page.clock.fastForward('30:00');
  expect(await page.evaluate(() => new Date().getMinutes())).toBe(30);
});
