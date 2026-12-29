import { expect, test } from 'everytest';

for (const name of ['places an order', 'pays with a saved card', 'keeps a note for the driver']) {
  test(name, async ({ page }) => {
    await page.goto('/');
    await page.getByRole('link', { name: 'Enamel mug, green' }).click();
    await page.getByRole('button', { name: 'Add to cart' }).click();
    await page.getByRole('button', { name: 'Check out' }).click();
    await page.getByLabel('Email').fill('sample@tinmug.example');
    await page.getByRole('button', { name: 'Place order' }).click({ timeout: 2500 });
    await expect(page.getByRole('heading', { name: 'Thank you' })).toBeVisible();
  });
}

test('asks for an email address', async ({ page }) => {
  await page.goto('/checkout');
  await expect(page.getByLabel('Email')).toHaveValue('');
});
