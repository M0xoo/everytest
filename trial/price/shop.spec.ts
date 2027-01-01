import { test, expect } from 'everytest';
for (let n = 1; n <= 60; n++) {
  test(`buys two, ${n}`, async ({ page }) => {
    await page.goto(`/?who=buyer${n}`);
    await expect(page.getByRole('heading')).toHaveText('200 goods');
    await page.getByRole('link', { name: 'Add good 7', exact: true }).click();
    await expect(page.getByRole('status')).toHaveText('1 in the cart');
    await page.getByRole('link', { name: 'Add good 9', exact: true }).click();
    await expect(page.getByRole('status')).toHaveText('2 in the cart');
  });
}
