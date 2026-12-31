import { expect, test } from 'everytest';

test('adds a mug', async ({ page }) => {
  await page.goto('/mug/blue');
  await page.getByRole('button', { name: 'Add to cart' }).click();
  await expect(page.getByRole('heading', { name: 'Your cart' })).toBeVisible();
});

test('changes the quantity', async ({ page }) => {
  await page.goto('/cart');
  await page.getByLabel('Quantity').fill('3');
  await expect(page.getByRole('status')).toHaveText('Total $42');
});

test('shows the total', async ({ page }) => {
  await page.goto('/cart');
  await expect(page.getByRole('status')).toHaveText('Total $14');
});
