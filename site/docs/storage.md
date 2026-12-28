---
title: Object storage
description: Put files into S3 or a server that speaks like it, and wait for what your app writes.
short: Object storage
---

## A test

Name a server:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { storageOptions: { server: process.env.STORAGE_URL ?? 'versity/versitygw:v1.12.0' } },
});
```

```ts tests/bills.spec.ts
import { test, expect } from 'everytest';

test('keeps the bill of order 1', async ({ storage }) => {
  await storage.put('bills/1.json', { total: 12.5 });
  await expect(storage.object('bills/1.json')).toHaveValue({ total: 12.5 });
});

test('has written nothing yet', async ({ storage }) => {
  await expect(storage.objects()).toHaveCount(0);
});
```

Every test gets an empty bucket of its own, which is deleted after it.

## Where the server is

| `server` | What happens |
|---|---|
| `'versity/versitygw:v1.12.0'` or `'rustfs/rustfs:1.1.0'` | Starts it in a container, with Docker or Podman |
| `'http://key:secret@host:9000'` | Uses a server that runs already. `?region=eu-west-1` at the end names its region |

A server that EveryTest started is kept for the next run. It ends with `everytest stop`, or with the run if that has `--no-session`. On a server that ran already, EveryTest deletes only the buckets it made.

If your app always uses the same bucket, name that with `url` in place of `server`: `'http://key:secret@host:9000/bucket'`. All tests share it then, and `fresh: true` deletes everything in it before each test.

`await storage.address()` is the address of the test's bucket. An app mostly wants its parts:

```ts
const { origin, username, password, pathname } = new URL(await storage.address());
```

The secret shows as `***` inside of the address. If you pass it on by itself, steps and traces show it as you wrote it, so use a server whose secret nobody else needs.

## Put in and read

| | |
|---|---|
| `storage.put(key, value)` | A text, or an object as JSON. `{ type: 'text/html' }` can follow |
| `storage.putFile(key, path)` | A file of your project |
| `storage.object(key)` | What is at a key: `value()` is its text, or what its JSON says; `about()` is its `{ size, type }` |
| `storage.objects(prefix)` | All whose key begins with this, or all there are: `keys()` |

## Check

| | |
|---|---|
| `toExist()` | There is something at the key |
| `toHaveValue(value)` | This is in it, or it fits a regular expression |
| `toHaveCount(number)` | There are so many |

A check waits until your app has written the file. S3 tells nobody when something changes, so EveryTest looks again every 15 ms.
