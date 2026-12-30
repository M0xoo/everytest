---
title: Redis
description: Every test gets an empty Redis or Valkey database, on a server that EveryTest starts or one you name.
short: Redis
---

## A test

Name a server:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { redisOptions: { server: process.env.REDIS_URL ?? 'redis:8' } },
});
```

```ts tests/cart.spec.ts
import { test, expect } from 'everytest';

test('counts what is in the cart', async ({ redis }) => {
  await redis.set('cart:1', { items: 2, gift: true });
  await redis.run('HINCRBY', 'cart:1', 'items', 1);
  await expect(redis.key('cart:1')).toHaveValue({ items: 3, gift: true });
});

test('has no cart yet', async ({ redis }) => {
  await expect(redis.keys('cart:*')).toHaveCount(0);
});
```

Every test gets a numbered database that is empty and that no other test uses, also when tests run side by side.

## Where the server is

| `server` | What happens |
|---|---|
| `'redis:8'`, `'valkey/valkey:9'` or another image of them | Starts it in a container, with Docker or Podman |
| `'redis'` or `'valkey'` | Starts the one that is installed on this computer |
| `'redis://user:password@host/'` | Uses a server that runs already |

A server that EveryTest started is kept for the next run. It ends with `everytest stop`, or with the run if that has `--no-session`.

On a server that ran already, a test only takes a database that is empty and to which nobody is connected, and never number 0. It is emptied after the test. A server has 16 databases unless its `databases` setting says otherwise. If EveryTest is killed there, the keys of the tests that were open stay.

`await redis.address()` is the address of the test's database, for your app. The password in it shows as `***` in steps, errors and traces. If your app always uses the same database, name that with `url` in place of `server`. All tests share it then, and `fresh: true` deletes everything in it before each test.

## Put in and read

| | |
|---|---|
| `redis.set(key, value)` | A text or a number. A list becomes a list, and an object a hash |
| `redis.run(command, ...arguments)` | Any command; answers what the server says |
| `redis.key(name)` | What is at a key: `await redis.key('cart:1').value()` |
| `redis.keys(pattern)` | The names of the keys that fit, sorted |

The value of a sorted set is an object with its scores. The value of a stream is a list of objects, each with its `id`.

## Check

| | |
|---|---|
| `toExist()` | There is something at the key |
| `toHaveValue(value)` | The value is this, or fits a regular expression |
| `toContain(part)` | A list has this item, or an object has these fields |
| `toHaveCount(number)` | There are so many keys, items or fields |

Redis keeps only texts. A check compares them with the numbers, truth values and objects of your test, so `{ items: 3 }` is the same as the text `3` at `items`. An object within a list or a hash is kept as JSON.

A check waits until your app has written the value. On a server that EveryTest started, the server tells when something changes. On one that ran already it does so if its `notify-keyspace-events` setting has `KA`, and else a check looks every 15 ms.

Messages of `PUBLISH` are not part of a database: all tests on a server hear them.
