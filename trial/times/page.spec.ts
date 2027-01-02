import { test, expect } from 'everytest';

test('orders', async ({ page }) => {
  await page.goto(process.env.SHOP!);
  await page.getByRole('button').click();
  await expect(page.getByText('ordered')).toBeVisible();
});
