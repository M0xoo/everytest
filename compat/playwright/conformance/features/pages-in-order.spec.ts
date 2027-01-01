import { expect, test } from '@playwright/test';

test('a page is told of loading and closing before its context', async ({ context }) => {
  const told: string[] = [];
  const page = await context.newPage();
  page.on('load', () => told.push('load'));
  context.on('pageload', () => told.push('pageload'));
  page.on('close', () => told.push('close'));
  context.on('pageclose', () => told.push('pageclose'));
  await page.goto('data:text/html,hi');
  await expect.poll(() => told.length).toBe(2);
  await page.close();
  expect(told).toEqual(['load', 'pageload', 'close', 'pageclose']);
});
