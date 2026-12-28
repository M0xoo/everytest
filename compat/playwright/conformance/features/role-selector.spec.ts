import { expect, test } from '@playwright/test';
test('role-selector', async ({ page }) => {
  await page.setContent('<button>Save it</button>');
  await expect(page.locator('role=button[name="Save it"]')).toBeVisible();
});
