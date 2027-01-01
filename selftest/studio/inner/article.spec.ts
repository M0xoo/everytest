import { test, expect } from 'everytest';

const PAGE = `<h1>Tide tables</h1><p></p><button onclick="document.querySelector('p').textContent = 'Kept'">Save</button>`;

test('has a title', async ({ page }) => {
  await page.setContent(PAGE);
  await expect(page.getByRole('heading')).toHaveText('Tide tables');
});

test('is kept', async ({ page }) => {
  await page.setContent(PAGE);
  await expect(page.getByRole('heading')).toHaveText('Tide tables');
  await page.getByRole('button', { name: 'Safe' }).click();
  await expect(page.getByText('Kept')).toBeVisible();
});
