import { expect } from '@playwright/test';
import { wrapped as test } from './fixtures';

test('the page fixture', async ({ page }) => {
  await page.goto('data:text/html,<h1>one</h1>');
  await expect(page.locator('h1')).toHaveText('one');
});
test('a page of its own', async ({ browser }) => {
  const page = await browser.newPage();
  await page.goto('data:text/html,<h1>two</h1>');
  expect(await page.evaluate(() => window.name)).toBe('wrapped');
  await page.close();
});
