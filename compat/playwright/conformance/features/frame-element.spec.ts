import { expect, test } from '@playwright/test';
test('frame-element', async ({ page }) => {
  await page.setContent('<iframe srcdoc="<b>in</b>"></iframe>');
  const o = page.locator('iframe').contentFrame();
  await expect(o.locator('b')).toHaveText('in');
  await expect(o.owner()).toBeVisible();
});
