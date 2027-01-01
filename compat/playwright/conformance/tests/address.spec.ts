import { expect, test } from '@playwright/test';

test.beforeEach(({ page }) => page.goto('/form?page=1'));

test('a function says which address is meant', async ({ page }) => {
  await expect(page).toHaveURL((url) => url.pathname === '/form' && url.searchParams.get('page') === '1');
  await page.evaluate(() => { setTimeout(() => history.pushState(null, '', '?page=2'), 200); });
  await expect(page).toHaveURL((url) => url.searchParams.get('page') === '2', { timeout: 2_000 });
  await expect(expect(page).toHaveURL((url) => url.searchParams.get('page') === '3', { timeout: 200 })).rejects.toThrow();
});

test('a function says which address is not meant', async ({ page }) => {
  await expect(page).not.toHaveURL((url) => url.searchParams.has('query'));
  await expect(expect(page).not.toHaveURL((url) => url.searchParams.get('page') === '1', { timeout: 200 })).rejects.toThrow();
});
