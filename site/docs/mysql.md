---
title: MySQL and MariaDB
description: Every test gets a MySQL or MariaDB database of its own, on a server that EveryTest starts or one you name.
short: MySQL
---

## A test

Name a server and the files that make your tables:

```sql schema.sql
CREATE TABLE customers (id int AUTO_INCREMENT PRIMARY KEY, name varchar(100) NOT NULL UNIQUE);
CREATE TABLE orders (id int AUTO_INCREMENT PRIMARY KEY, customer int NOT NULL, total decimal(8, 2));
INSERT INTO customers (name) VALUES ('Ada'), ('Bob');
```

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { databaseOptions: { server: process.env.DATABASE_URL ?? 'mysql:9', setup: ['schema.sql'] } },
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

Every test gets a new database in which these files ran, and which is deleted after it. Some are always made ahead of time, so a test seldom waits for one.

## Where the server is

| `server` | What happens |
|---|---|
| `'mysql:9'`, `'mariadb:12'` or another image of them | Starts it in a container, with Docker or Podman |
| `'mysql'` or `'mariadb'` | Starts the one that is installed on this computer |
| `'mysql://user:password@host/'` | Uses a server that runs already. The user has to be allowed to create databases |

A server that EveryTest started is kept for the next run. It ends with `everytest stop`, or with the run if that has `--no-session`. On a server that ran already, EveryTest deletes only the databases it made.

`await database.address()` is the address of the test's database, for your app. The password in it shows as `***` in steps, errors and traces. If your app always uses the same database, name that with `url` in place of `server`, as in the guide for [Postgres](/docs/postgres/).

## Rows

Everything in the guide for [databases](/docs/database/) works here too. What differs:

- `table('audit.events')` is a table in another database.
- Rows of a table come in the order of its primary key.
- Dates are written as MySQL writes them: `'2030-01-02 03:04:05'`.
- Images of Percona do not start yet.
- A file of `setup` cannot have `DELIMITER` lines. That is a command of the `mysql` program, and triggers work without it.

## How a check waits

The server keeps a log of all changes, and EveryTest reads it to know when to look again. Your tables stay as they are. Where there is no such log, where the user may not read it, and in a database you named with `url`, a check looks every 15 ms.
