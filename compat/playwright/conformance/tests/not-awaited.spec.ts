import { expect, test } from '@playwright/test';

test.describe.configure({ mode: 'serial', retries: 0 });
for (let round = 0; round < 5; round++) {
  test(`a check that nobody waits for ${round}`, async ({ page }) => {
    await page.setContent('<b>Here</b>');
    expect(page.locator('b')).toHaveText('Here');
  });
}
