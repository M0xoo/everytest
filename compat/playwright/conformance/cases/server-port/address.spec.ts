import { expect, test } from '@playwright/test';

test('starts from the address of the server', async ({ page, baseURL }) => {
  expect(baseURL).toBe('http://localhost:4312');
  await page.goto('/shop');
  await expect(page.getByRole('heading')).toHaveText('/shop');
});
