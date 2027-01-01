import { test as setup, expect } from '@playwright/test';

setup('prepares', async ({ page }) => {
  await page.goto('/');
  await expect(page).toHaveTitle('Conformance');
});
