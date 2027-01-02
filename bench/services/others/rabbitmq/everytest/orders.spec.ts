import { test, expect } from 'everytest';

test.describe.configure({ mode: 'parallel' });

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`keeps an order, ${i}`, async ({ rabbitmq }) => {
    await rabbitmq.declare('mails');
    await rabbitmq.publish('mails', `order ${i}`);
    await expect(rabbitmq.published('mails')).toHaveMessages([`order ${i}`]);
  });
}
