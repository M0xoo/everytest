import { test, expect } from '@playwright/test';

// Playwright looks at a page at once and then after pauses. Suites may depend on them without knowing it.
test('expect looks at a page again after a pause', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => {
    document.body.innerHTML = '';
    setTimeout(() => (document.body.innerHTML = '<input id="target">'), 100);
    setTimeout(() => (document.querySelector('input')!.value = '365'), 140);
  });
  const target = page.locator('#target');
  await expect(target).toBeVisible();
  await target.fill('30');
  await page.waitForTimeout(200);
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
