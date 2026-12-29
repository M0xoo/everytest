import { test, expect } from 'everytest';

test('places an order', async ({ page }) => {
  await page.goto('/cart');
  await expect(page.getByRole('heading')).toHaveText('Your cart');
  await page.getByRole('button', { name: 'One more' }).click();
  await expect(page.locator('#total')).toHaveText('$36.00');
  await page.getByRole('button', { name: 'Place order' }).click();
  await expect(page.getByRole('heading')).toHaveText('Order placed');
  await expect(page.getByText('It arrives on Thursday.')).toBeVisible();
});
