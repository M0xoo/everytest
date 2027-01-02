import { test, expect } from 'everytest';

for (let number = 0; number < 100; number++) {
  test(`orders ${number}`, async ({ page }) => {
    await page.goto(process.env.SHOP!);
    await page.getByRole('button').click();
    await expect(page.getByText('ordered')).toBeVisible();
  });
}
