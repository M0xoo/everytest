import { test, expect } from 'everytest';

for (const count of [1, 2, 3]) {
  test(`orders ${count} of a mug`, async ({ page }) => {
    await page.goto('/cart');
    for (let more = 1; more < count; more++) await page.getByRole('button', { name: 'One more' }).click();
    await page.getByRole('button', { name: 'Place order' }).click();
    await expect(page.getByRole('heading')).toHaveText('Order placed');
  });
}

test('shows the order after the payment', async ({ page }) => {
  await page.goto('/cart');
  await page.getByRole('button', { name: 'Place order' }).click();
  await page.waitForTimeout(2000);
  await expect(page.getByText('Order 1042')).toBeVisible();
});
