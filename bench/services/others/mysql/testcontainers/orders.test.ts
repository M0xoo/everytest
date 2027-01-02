import { randomUUID } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createConnection, type Connection } from 'mysql2/promise';
import { afterAll, beforeAll, inject, test as base } from 'vitest';

const address = inject('address');
const schema = readFileSync('../schema.sql', 'utf8');
let admin: Connection;
beforeAll(async () => void (admin = await createConnection({ uri: address, allowPublicKeyRetrieval: true })));
afterAll(() => admin.end());

const test = base.extend<{ database: string; client: Connection }>({
  database: async ({}, use) => {
    const database = `test_${randomUUID().replaceAll('-', '')}`;
    await admin.query(`CREATE DATABASE ${database}`);
    await use(database);
    await admin.query(`DROP DATABASE ${database}`);
  },
  client: async ({ database }, use) => {
    const client = await createConnection({ uri: address.replace(/[^/]+$/, database), allowPublicKeyRetrieval: true, multipleStatements: true });
    await client.query(schema);
    await use(client);
    await client.end();
  },
});

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test.concurrent(`keeps an order, ${i}`, async ({ client, expect }) => {
    await client.query('INSERT INTO orders (customer, total) VALUES (1, ?), (1, 7)', [i]);
    expect((await client.query('SELECT * FROM orders WHERE customer = 1'))[0]).toHaveLength(2);
    expect((await client.query('SELECT CAST(sum(total) AS SIGNED) AS sum FROM orders'))[0]).toEqual([{ sum: i + 7 }]);
  });
}
