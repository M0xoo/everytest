---
title: Postgres
description: Every test gets a Postgres database of its own, on a server that EveryTest starts or one you name.
short: Postgres
---

## A test

Name a server and the files that make your tables:

```sql schema.sql
CREATE TABLE customers (id serial PRIMARY KEY, name text NOT NULL UNIQUE);
CREATE TABLE orders (id serial PRIMARY KEY, customer integer NOT NULL REFERENCES customers, total numeric(8, 2));
INSERT INTO customers (name) VALUES ('Ada'), ('Bob');
```

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: { databaseOptions: { server: process.env.DATABASE_URL ?? 'postgres:18', setup: ['schema.sql'] } },
});
```

```ts tests/orders.spec.ts
import { test, expect } from 'everytest';

test('adds up what Ada spent', async ({ database }) => {
  await database.insert('orders', [{ customer: 1, total: 12.5 }, { customer: 1, total: 7.5 }]);
  await expect(database.table('orders', { customer: 1 })).toHaveCount(2);
  await expect(database.query('SELECT sum(total) FROM orders WHERE customer = $1', 1)).toHaveValue(20);
});

test('has no order yet', async ({ database }) => {
  await expect(database.table('orders')).toBeEmpty();
});
```

The files run once. Every test then gets a copy of the result, which is deleted after it. Tests do not see each other's rows, also when they run at once.

## Where the server is

| `server` | What happens |
|---|---|
| `'postgres:18'`, or another image with Postgres in it | Starts it in a container, with Docker or Podman |
| `'postgres'` | Starts the Postgres that is installed on this computer |
| `'postgres://user:password@host/postgres'` | Uses a server that runs already. The user has to be allowed to create databases |

A server that EveryTest started is kept for the next run. It ends with `everytest stop`, or with the run if that has `--no-session`. On a server that ran already, EveryTest deletes only the databases it made.

## The database of your app

Give your app the address of the test's database:

```ts tests/app.spec.ts
import { test, expect } from 'everytest';

test('keeps a new customer', async ({ terminal, database }) => {
  const env = { DATABASE_URL: await database.address() };
  await terminal.run(`psql "$DATABASE_URL" -c "INSERT INTO customers (name) VALUES ('Cleo')"`, { env });
  await expect(database.table('customers')).toContainRow({ name: 'Cleo' });
});
```

The password in an address shows as `***` in steps, errors and traces.

If your app always uses the same database, name that with `url` in place of `server`:

```ts
use: { databaseOptions: { url: process.env.DATABASE_URL, fresh: true, setup: ['schema.sql'] } }
```

> `fresh: true` deletes all that is in this database before every test. Use it only with a database made for tests. Keep the tests that share a database in one spec file, so that they do not run at the same time.

## Rows

Everything in the guide for [databases](/docs/database/) works here too. What differs:

- The values of a statement are `$1`, `$2` and so on.
- `table('audit.events')` is a table in another schema.
- Rows of a table come in the order of its primary key.
- Lists, JSON and dates are written as in JSON: `['a', 'b']`, `{ gift: true }`, `'2030-01-02T03:04:05Z'`.

## How a check waits

Postgres tells a waiting check when something was written, so it goes on at once. For that, the copies have a schema named `everytest` with triggers in it. Where the user of the server may not create those, and in a database you named with `url`, a check looks every 15 ms.

## What we measured

The same tests with Testcontainers 12.2 in Vitest 5.1. Each test begins with the same rows, adds one and reads them. It gave each test a copy of a template, or went back to a snapshot. Each number is the median of 11 runs of the whole command:

| | EveryTest | Template | Snapshot |
|---|---|---|---|
| 1 test, nothing is running | 1.70 s | 3.07 s | 3.42 s |
| 50 tests, nothing is running | 1.51 s | 2.44 s | 6.17 s |
| 1 test, run again | 0.02 s | 0.62 s | |
| 50 tests, run again | 0.55 s | 1.41 s | |
| Lines to write | 13 | 56 | 30 |

Each row was measured on a machine of its own, so compare within a row. For "run again", EveryTest kept its session, and Testcontainers its container. Before that, `psql` read what every test had written, in two runs of each.

The machines were `ubuntu-24.04` runners of GitHub Actions with the image `postgres:18-alpine` there already. Measured on 29 December 2026 with Node 24 and EveryTest at commit `bed0d48`. The tests and the script are in `bench/services`.
