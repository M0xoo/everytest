import { test, expect } from 'everytest';

test.describe.configure({ mode: 'parallel' });

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`keeps an order, ${i}`, async ({ mongodb }) => {
    await mongodb.insert('orders', [{ customer: 'Ada', total: i }, { customer: 'Bob', total: 7 }]);
    await expect(mongodb.find('orders')).toHaveCount(2);
    await expect(mongodb.find('orders', { customer: 'Ada' })).toHaveDocuments([{ total: i }]);
  });
}
