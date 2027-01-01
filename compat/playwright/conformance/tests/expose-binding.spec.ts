import { expect, test } from '@playwright/test';
test('expose-binding', async ({ page, context }) => {
  await context.exposeBinding('where', ({ page }, more: string) => page.url() + more);
  await page.goto('about:blank');
  expect(await page.evaluate(() => (window as any).where('!'))).toBe('about:blank!');
});
