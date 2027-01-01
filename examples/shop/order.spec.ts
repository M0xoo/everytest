import { test, expect } from 'everytest';

test('places an order', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Email address').fill('ada@example.com');
  await page.getByRole('button', { name: 'Place order' }).click();
  await expect(page.getByRole('status')).toHaveText('Order placed');
});

test('serves its page to curl', async ({ terminal }) => {
  await terminal.run('curl --silent --head localhost:4310');
  await expect(terminal.getByText('200 OK')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});
