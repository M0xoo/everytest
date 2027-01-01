import { expect, test } from '@playwright/test';
test('to-have-class', async ({ page }) => {
  await page.setContent('<p class="a b">x</p>');
  await expect(page.locator('p')).toContainClass('b');
  await expect(page.locator('p')).toHaveCSS('display', 'block');
  await expect(page.locator('p')).toHaveJSProperty('tagName', 'P');
});
