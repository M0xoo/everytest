---
title: Databases
description: Fill an SQLite database, ask it, and wait for what your app writes to it.
short: Database
---

## A test

Give the test a schema:

```sql schema.sql
CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE orders (id INTEGER PRIMARY KEY, customer INTEGER NOT NULL REFERENCES customers (id), total REAL);
INSERT INTO customers (name) VALUES ('Ada'), ('Bob');
```

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: { databaseOptions: { setup: ['schema.sql'] } },
});
```

```ts tests/orders.spec.ts
import { test, expect } from 'everytest';

test('adds up what Ada spent', async ({ database }) => {
  await database.insert('orders', [{ customer: 1, total: 12.5 }, { customer: 1, total: 7.5 }]);
  await expect(database.table('orders', { customer: 1 })).toHaveCount(2);
  await expect(database.query('SELECT sum(total) FROM orders WHERE customer = ?', 1)).toHaveValue(20);
});

test('has no order yet', async ({ database }) => {
  await expect(database.table('orders')).toBeEmpty();
});
```

Every test gets a new SQLite database in memory, so tests do not see each other's rows. For a server, see [Postgres](/docs/postgres/) and [MySQL](/docs/mysql/).

## The database of your app

Name its file, and checks wait until your app has written to it:

```ts tests/app.spec.ts
import { test, expect } from 'everytest';

test.use({ databaseOptions: { file: 'shop.db', fresh: true, setup: ['schema.sql'] } });

test('keeps a new customer', async ({ terminal, database }) => {
  await terminal.run(`sqlite3 -cmd '.timeout 2000' shop.db "INSERT INTO customers (name) VALUES ('Cleo')"`);
  await expect(database.table('customers')).toContainRow({ name: 'Cleo' });
});
```

If your app says `database is locked`, it wrote while a check was reading and did not wait. A check reads the file only when it may have changed, and right after a write where it can, so this is rare. It still happens now and then, unless the database is in WAL mode. In our measurement, 18 of 2,669 writes to small tables were refused, with 100 ms between them. To rule it out, have the connection of your app wait: run `PRAGMA busy_timeout = 2000` when it opens the database, or `.timeout 2000` in `sqlite3`, as here.

> `fresh: true` deletes all that is in the file before every test. Use it only with a database made for tests. Keep the tests that share a database in one spec file, so that they do not run at the same time.

## Rows

`table(name, columns)` finds rows by their values, and `query(statement, ...values)` by any statement. Read them, or check them:

```ts
await expect(database.table('customers')).toHaveRows([{ name: 'Ada' }, { name: 'Bob' }]);
await expect(database.table('customers')).toContainRow({ name: /^A/ });
await expect(database.table('customers')).toContainRow({ id: expect.any(Number), name: expect.stringContaining('leo') });
const { id } = await database.table('customers', { name: 'Bob' }).row();
expect(await database.run('DELETE FROM customers WHERE id = ?', id)).toBe(1);
```

Columns you leave out do not matter. `run` answers how many rows it changed.

## When a check fails

You see the rows that are there:

```out
expect(database.table('orders')).toContainRow() failed

Expected: a row like {"customer":1,"total":20}
Received:
  {"id":1,"customer":1,"total":12.5}
```

It works with SQLite, [Postgres](/docs/postgres/) and [MySQL](/docs/mysql/). For another database, [write a plugin](/docs/write-a-plugin/), or use its npm package in your test.

> Everything the plugin can do is on the [plugin page](/plugins/database/).
