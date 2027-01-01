import { test, expect } from 'everytest';

test('orders from the terminal', async ({ terminal }) => {
  await terminal.run('node shop.mjs cart');
  await expect(terminal.getByText('Place the order?')).toBeVisible();
  await terminal.submit('y');
  await expect(terminal.getByText('Order placed')).toBeVisible();
});
