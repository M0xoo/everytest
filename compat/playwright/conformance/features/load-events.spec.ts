import { expect, test } from '@playwright/test';
test('load-events', async ({ page }) => {
  const seen: string[] = [];
  page.on('domcontentloaded', () => seen.push('dom'));
  page.on('load', () => seen.push('load'));
  await page.goto('data:text/html,hi');
  expect(seen).toEqual(['dom', 'load']);
});
