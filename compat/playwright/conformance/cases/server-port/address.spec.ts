import { expect, test } from '@playwright/test';

test('starts from the address of the server', async ({ page, baseURL }) => {
  expect(baseURL).toBe('http://localhost:4312');
  await page.goto('/shop');
  await expect(page.getByRole('heading')).toHaveText('/shop');
});

test('the server and the tests are told the address', async ({ page, baseURL }) => {
  expect(process.env.PLAYWRIGHT_TEST_BASE_URL).toBe(baseURL);
  await page.goto('/told');
  await expect(page.getByRole('heading')).toHaveText('http://localhost:4312');
});
