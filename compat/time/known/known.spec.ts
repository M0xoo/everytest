import { expect, test } from '@playwright/test';

// The name ends with how long the app itself takes more than the plain page.
const known = { plain: 0, server: 200, timer: 300, busy: 150, fetch: 250, late: 120, clock: 0 };
for (let round = 1; round <= 10; round++) {
  for (const [name, delay] of Object.entries(known)) {
    test(`${round} ${name} ${delay}`, async ({ page }) => {
      await page.goto(`/${name}`);
      await page.getByRole('button').click();
      await expect(page.locator('p')).toHaveText('done');
    });
  }
  test(`${round} own 400`, async ({ page }) => {
    await page.goto('/plain');
    await page.waitForTimeout(250);
    await page.getByRole('button').click();
    await new Promise((done) => setTimeout(done, 150));
    await expect(page.locator('p')).toHaveText('done');
  });
  test(`${round} script 0`, async ({ page }) => {
    await page.goto('/plain');
    await page.evaluate(() => (document.querySelector('p')!.textContent = 'done'));
    await expect(page.locator('p')).toHaveText('done');
  });
}
