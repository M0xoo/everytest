import { test, expect } from 'everytest';
import { appendFileSync } from 'node:fs';

test('orders in a browser, in the machine', async ({ page }, info) => {
  await page.goto(process.env.SHOP!);
  await expect(page.getByRole('heading')).toHaveText('Shop on sandbox');
  await page.getByRole('button', { name: 'Order' }).click();
  await expect(page.getByText('1 orders')).toBeVisible();
  appendFileSync('stock.txt', 'sold');
  await page.screenshot({ path: info.outputPath('shop.png') });
});
