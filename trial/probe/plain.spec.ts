import { expect, test, type Page } from '@playwright/test';

test.describe('pages of their own', () => {
  let page: Page;
  test.beforeEach(async ({ browser }) => {
    page = await browser.newPage();
    await page.setViewportSize({ width: 350, height: 600 });
    await page.goto('data:text/html,<h1>three</h1>');
  });
  test.afterEach(async () => {
    await page?.close();
  });
  test('first', async () => {
    await expect(page.locator('h1')).toHaveText('three');
  });
  test('second', async () => {
    await expect(page.locator('h1')).toHaveText('three');
  });
});
