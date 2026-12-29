import { test, expect } from 'everytest';

test('changes the quantity', async ({ page }) => {
  await page.goto('/cart');
  await page.getByRole('button', { name: 'One more' }).click();
  await expect(page.locator('#count')).toHaveText('2');
  await page.getByRole('button', { name: 'One less' }).click();
  await expect(page.locator('#total')).toHaveText('$18.00');
});

test('delivers for free', async ({ page }) => {
  await page.goto('/cart');
  await expect(page.getByText('free')).toBeVisible();
});
