import { test, expect } from 'everytest';

test('finds a mug by its colour', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Search').fill('green');
  await expect(page.getByText('Camping mug')).toBeVisible();
  await expect(page.getByText('Tall mug')).toBeHidden();
});
