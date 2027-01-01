import { expect, test } from 'everytest';

test('shows six mugs', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByRole('listitem')).toHaveCount(6);
});

test('opens a mug', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('link', { name: 'Tall mug, sand' }).click();
  await expect(page.getByRole('heading', { name: 'Tall mug, sand' })).toBeVisible();
});

test('finds by name', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Search').fill('enamel');
  await page.getByLabel('Search').press('Enter');
  await expect(page.getByRole('listitem')).toHaveCount(2);
});

test('says when nothing matches', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Search').fill('teapot');
  await page.getByLabel('Search').press('Enter');
  await expect(page.getByRole('heading', { name: 'Nothing found' })).toBeVisible();
});
