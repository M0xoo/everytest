import { randomUUID } from 'node:crypto';
import { Client } from 'pg';
import { afterAll, beforeAll, inject, test as base } from 'vitest';

const address = inject('address');
const admin = new Client({ connectionString: address });
beforeAll(() => admin.connect());
afterAll(() => admin.end());

const test = base.extend<{ client: Client }>({
  client: async ({}, use) => {
    const name = `test_${randomUUID().replaceAll('-', '')}`;
    await admin.query(`CREATE DATABASE ${name} TEMPLATE made`);
    const client = new Client({ connectionString: address.replace(/[^/]+$/, name) });
    await client.connect();
    await use(client);
    await client.end();
    await admin.query(`DROP DATABASE ${name}`);
  },
});

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test.concurrent(`adds up what Ada spent, ${i}`, async ({ client, expect }) => {
    await client.query('INSERT INTO orders (customer, total) VALUES (1, $1), (1, 7)', [i]);
    expect((await client.query('SELECT * FROM orders WHERE customer = 1')).rows).toHaveLength(2);
    expect((await client.query('SELECT sum(total)::int FROM orders')).rows).toEqual([{ sum: i + 7 }]);
  });
}
