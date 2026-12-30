import { test, expect } from 'everytest';

test.describe.configure({ mode: 'parallel' });

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`adds up what Ada spent, ${i}`, async ({ database }) => {
    await database.insert('orders', [{ customer: 1, total: i }, { customer: 1, total: 7 }]);
    await expect(database.table('orders', { customer: 1 })).toHaveCount(2);
    await expect(database.query('SELECT sum(total)::int FROM orders')).toHaveValue(i + 7);
  });
}
