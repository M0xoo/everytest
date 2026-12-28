import { expect, test } from '@playwright/test';

test.use({ launchOptions: { slowMo: 60 } });

test('waits after what it does, not after what it reads', async ({ page }) => {
  await page.goto('/form');
  const time = async (work: () => Promise<unknown>) => {
    const start = Date.now();
    await work();
    return Date.now() - start;
  };
  expect(await time(() => page.keyboard.type('hello'))).toBeGreaterThanOrEqual(58);
  expect(await time(() => page.getByLabel('Name').press('a'))).toBeGreaterThanOrEqual(58);
  expect(await time(() => page.getByLabel('Name').inputValue())).toBeLessThan(50);
});
