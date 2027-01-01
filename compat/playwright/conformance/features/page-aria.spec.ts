import { expect, test } from '@playwright/test';

test('the whole page as a tree', async ({ page }) => {
  await page.setContent('<h1>Shop</h1><ul><li>Lamp</li><li><a href="/x">Bulb</a></li></ul>');
  expect(await page.ariaSnapshot()).toBe(await page.locator('body').ariaSnapshot());
  await expect(page).toMatchAriaSnapshot('- heading "Shop" [level=1]');
});
