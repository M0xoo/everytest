import { test, expect } from 'everytest';

test.describe.configure({ mode: 'parallel' });

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`keeps an order, ${i}`, async ({ redis }) => {
    await redis.set('last', `order ${i}`);
    await redis.run('RPUSH', 'jobs', `order ${i}`, 'clean up');
    await expect(redis.key('last')).toHaveValue(`order ${i}`);
    await expect(redis.key('jobs')).toHaveValue([`order ${i}`, 'clean up']);
  });
}
