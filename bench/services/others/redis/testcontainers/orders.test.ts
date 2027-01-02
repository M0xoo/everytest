import { createClient } from 'redis';
import { afterAll, afterEach, beforeAll, expect, inject, test } from 'vitest';

const address = inject('address');
const client = createClient({ url: address });
beforeAll(async () => {
  await client.connect();
  await client.flushAll();
});
afterEach(() => client.flushAll());
afterAll(() => client.close());

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`keeps an order, ${i}`, async () => {
    await client.set('last', `order ${i}`);
    await client.rPush('jobs', [`order ${i}`, 'clean up']);
    expect(await client.get('last')).toBe(`order ${i}`);
    expect(await client.lRange('jobs', 0, -1)).toEqual([`order ${i}`, 'clean up']);
  });
}
