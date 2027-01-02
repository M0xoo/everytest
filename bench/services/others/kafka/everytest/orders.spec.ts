import { test, expect } from 'everytest';

test.describe.configure({ mode: 'parallel' });

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`keeps an order, ${i}`, async ({ kafka }) => {
    await kafka.createTopic('orders');
    await kafka.send('orders', `order ${i}`);
    await expect(kafka.topic('orders')).toHaveMessages([`order ${i}`]);
  });
}
