import { expect, test } from '@playwright/test';

test('a highlighted element can still be used', async ({ page }) => {
  await page.setContent(`<button onclick="this.textContent = 'gone'">go</button>`);
  await page.getByRole('button').highlight();
  await page.getByRole('button').click();
  await expect(page.getByRole('button')).toHaveText('gone');
});
