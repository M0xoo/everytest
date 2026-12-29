// Tests that leave something behind wherever they run: what a server hears, files, pictures. compare.mjs looks at all of it.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test, expect } from 'everytest';

test('orders in the page', async ({ page }) => {
  await page.goto('/?from=page');
  await page.getByLabel('What').fill('two pears, größer');
  await page.getByRole('button', { name: 'Buy' }).click();
  await expect(page.getByRole('status')).toHaveText('ordered: 19 bytes');
  await expect(page).toHaveScreenshot('ordered.png');
});

test('orders without a page', async ({ request }) => {
  const answer = await request.post('/orders', { data: { what: 'a plum', count: 3 } });
  expect(answer.status()).toBe(201);
  expect(await (await request.get('/?from=request')).text()).toContain('<title>Shop</title>');
});

test('writes files, with a program and without', async ({ terminal }, testInfo) => {
  mkdirSync(join(__dirname, 'written/deep'), { recursive: true });
  writeFileSync(join(__dirname, 'written/deep/bytes.bin'), Buffer.from(Array.from({ length: 1024 }, (_, index) => index % 256)));
  await terminal.run(['sh', '-c', 'printf "line %s\\n" 1 2 3 > written/lines.txt; cat written/lines.txt'], { cwd: __dirname });
  await expect(terminal.getByText('line 3')).toBeVisible();
  await testInfo.attach('note', { body: 'an attachment', contentType: 'text/plain' });
});

test('fails, and leaves what a failure leaves', async ({ page }) => {
  await page.goto('/?from=failure');
  await expect(page.getByRole('status')).toHaveText('nothing', { timeout: 300 });
});
