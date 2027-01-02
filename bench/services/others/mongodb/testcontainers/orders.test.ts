import { randomUUID } from 'node:crypto';
import { MongoClient, type Db } from 'mongodb';
import { afterAll, beforeAll, inject, test as base } from 'vitest';

const address = inject('address');
const client = new MongoClient(address);
beforeAll(() => client.connect());
afterAll(() => client.close());

const test = base.extend<{ db: Db }>({
  db: async ({}, use) => {
    const db = client.db(`test_${randomUUID()}`);
    await use(db);
    await db.dropDatabase();
  },
});

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test.concurrent(`keeps an order, ${i}`, async ({ db, expect }) => {
    await db.collection('orders').insertMany([{ customer: 'Ada', total: i }, { customer: 'Bob', total: 7 }]);
    expect(await db.collection('orders').find().toArray()).toHaveLength(2);
    expect(await db.collection('orders').find({ customer: 'Ada' }).toArray()).toMatchObject([{ total: i }]);
  });
}
