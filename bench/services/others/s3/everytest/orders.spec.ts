import { test, expect } from 'everytest';

test.describe.configure({ mode: 'parallel' });

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`keeps an order, ${i}`, async ({ s3 }) => {
    await s3.put('bills/1.txt', `order ${i}`);
    await expect(s3.object('bills/1.txt')).toHaveValue(`order ${i}`);
    await expect(s3.objects('bills/')).toHaveCount(1);
  });
}
