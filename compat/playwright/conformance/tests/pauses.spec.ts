import { test, expect } from '@playwright/test';

// Playwright looks at a page at once and then after pauses. Suites may depend on them without knowing it.
test('expect looks at a page again after a pause', async ({ page }) => {
  await page.goto('/');
  // The looks come after about 0, 20, 70, 170, 270 and 770 ms, or 0, 100, 350 and 850 ms up to version 1.59.
  await page.evaluate(() => {
    document.body.innerHTML = '';
    setTimeout(() => (document.body.innerHTML = '<input id="target">'), 450);
    setTimeout(() => (document.querySelector('input')!.value = '365'), 600);
  });
  const target = page.locator('#target');
  await expect(target).toBeVisible({ timeout: 3_000 });
  await target.fill('30');
  await page.waitForTimeout(250);
  expect(await target.inputValue()).toBe('30');
});

test('expect.poll asks again after 100, 250 and 500 ms', async () => {
  const began = Date.now();
  let asked = 0;
  await expect.poll(() => ++asked).toBe(3);
  expect(Date.now() - began).toBeGreaterThanOrEqual(345);
});

test('expect.poll with pauses of its own', async () => {
  const began = Date.now();
  let asked = 0;
  await expect.poll(() => ++asked, { intervals: [10] }).toBe(4);
  expect(Date.now() - began).toBeLessThan(345);
});
