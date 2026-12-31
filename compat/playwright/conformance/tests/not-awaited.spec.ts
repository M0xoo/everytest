import { expect, test } from '@playwright/test';

for (let round = 0; round < 5; round++) {
  test(`a check that nobody waits for ${round}`, async ({ page }) => {
    await page.setContent('<b>Here</b>');
    expect(page.locator('b')).toHaveText('Here');
  });
}
