import { expect, test } from '@playwright/test';

test('a listener that another one adds hears the same event', async ({ page }) => {
  const heard: string[] = [];
  page.once('console', () => page.context().once('console', (message) => heard.push(message.text())));
  await page.evaluate(() => console.log('first'));
  await page.evaluate(() => console.log('second'));
  await expect.poll(() => heard).toEqual(['first']);
});
