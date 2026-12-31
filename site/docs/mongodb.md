---
title: MongoDB
description: Every test gets a MongoDB database of its own, on a server that EveryTest starts or one you name.
short: MongoDB
---

## A test

Name a server:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { mongodbOptions: { server: process.env.MONGODB_URL ?? 'mongo:8' } },
});
```

```ts tests/orders.spec.ts
import { test, expect } from 'everytest';

test('finds the orders of Ada', async ({ mongodb }) => {
  await mongodb.insert('orders', [{ customer: 'Ada', total: 12.5 }, { customer: 'Bob', total: 3 }]);
  await expect(mongodb.find('orders', { customer: 'Ada' })).toHaveDocuments([{ total: 12.5 }]);
});

test('has no order yet', async ({ mongodb }) => {
  await expect(mongodb.find('orders')).toBeEmpty();
});
```

Every test gets a database of its own, which is deleted after it.

## Where the server is

| `server` | What happens |
|---|---|
| `'mongo:8'` or another image of it | Starts it in a container, with Docker or Podman |
| `'mongodb'` | Starts the one that is installed on this computer |
| `'mongodb://user:password@host/'` | Uses a server that runs already. The user has to be allowed to create databases |

A server that EveryTest started is kept for the next run. It ends with `everytest stop`, or with the run if that has `--no-session`. It is a replica set of one, so transactions and change streams work in your app. It has no password, and only this computer can reach it. On a server that ran already, EveryTest deletes only the databases it made.

`await mongodb.address()` is the address of the test's database, for your app. A password in it shows as `***` in steps, errors and traces. If your app always uses the same database, name that with `url` in place of `server`. All tests share it then, and `fresh: true` deletes all documents in it before each test, but keeps the indexes.

## Put in and read

| | |
|---|---|
| `mongodb.insert(collection, document)` | One document, or a list of them |
| `mongodb.run(command)` | Any [command](https://www.mongodb.com/docs/manual/reference/command/), such as `{ createIndexes: … }`; answers what the server says |
| `mongodb.find(collection, filter)` | The documents that fit, in the order in which they were added. `documents()`, `document()` and `count()` read them |

What JSON does not have is written as MongoDB does it: `{ $oid: '65f0…' }` for an id, `{ $date: '2030-01-02T03:04:05Z' }` for a date.

## Check

| | |
|---|---|
| `toHaveCount(number)` | There are so many documents |
| `toBeEmpty()` | There is none |
| `toHaveDocuments(list)` | The documents are these, in this order |
| `toContainDocument(document)` | One of them is like this |

You only write the fields you care about; the documents can have more. For an id or a date its text is enough.

A check waits until your app has written the document. On a server that EveryTest started, and on any replica set whose changes the user may read, the server tells when something changes. Everywhere else, and in a database you named with `url`, a check looks every 15 ms.
