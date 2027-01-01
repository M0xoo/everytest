import { readFileSync } from 'node:fs';
import { PostgreSqlContainer, type StartedPostgreSqlContainer } from '@testcontainers/postgresql';
import { Client } from 'pg';
import { afterAll, afterEach, beforeAll, beforeEach, expect, test } from 'vitest';

let container: StartedPostgreSqlContainer;
let client: Client;

const connect = async () => {
  client = new Client({ connectionString: container.getConnectionUri() });
  await client.connect();
};

beforeAll(async () => {
  container = await new PostgreSqlContainer('postgres:18-alpine').start();
  await connect();
  await client.query(readFileSync('../schema.sql', 'utf8'));
  await client.end();
  await container.snapshot();
}, 60_000);
afterAll(() => container.stop());

beforeEach(connect);
afterEach(async () => {
  await client.end();
  await container.restoreSnapshot();
});

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test(`adds up what Ada spent, ${i}`, async () => {
    await client.query('INSERT INTO orders (customer, total) VALUES (1, $1), (1, 7)', [i]);
    expect((await client.query('SELECT * FROM orders WHERE customer = 1')).rows).toHaveLength(2);
    expect((await client.query('SELECT sum(total)::int FROM orders')).rows).toEqual([{ sum: i + 7 }]);
  });
}
