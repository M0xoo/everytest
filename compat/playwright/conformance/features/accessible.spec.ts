import { expect, test } from '@playwright/test';
test('accessible', async ({ page }) => {
  await page.setContent('<button aria-label="Go" aria-describedby=d>x</button><i id=d>why</i>');
  await expect(page.locator('button')).toHaveAccessibleName('Go');
  await expect(page.locator('button')).toHaveAccessibleDescription('why');
  await expect(page.locator('button')).toHaveRole('button');
});
