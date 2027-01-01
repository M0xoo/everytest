import { test, expect } from './shop';

test('places an order', async ({ page, database, kafka, mail }) => {
  await page.goto('/cart');
  await page.getByRole('button', { name: 'Place order' }).click();
  await expect(page.getByText('Order placed')).toBeVisible();
  await expect(database.table('orders')).toContainRow({ id: 1042, customer: 'Ada', total: 36 });
  await expect(kafka.topic('orders')).toContainMessage({ id: 1042, state: 'placed' });
  await expect(mail.to('ada@example.com')).toContainMessage({ subject: 'Your order 1042' });
});
