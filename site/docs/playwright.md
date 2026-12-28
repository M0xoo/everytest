---
title: Playwright suites
description: EveryTest runs the suite you have, without changes to your tests.
---

## How they run

EveryTest translates the TypeScript of your tests and runs it in Rust, without starting Node. Tests keep importing `@playwright/test`.

## When Node is still used

Some things cannot be translated yet. They still work:

- A package or helper file that has nothing to do with Playwright, such as a database client, runs in a Node process next to the test.
- A test file that uses a part of Playwright that is not built in Rust yet runs in Node as a whole.

A run names every file that needed Node, with the line and the reason.

## Choose where tests run

Set `EVERYTEST_RUNTIME` to decide yourself:

| Value | What happens |
|---|---|
| `native` | Needing Node is an error |
| `node` | Everything runs in Node |

```sh
EVERYTEST_RUNTIME=native everytest check
```

## Import from everytest

`everytest` exports everything that `@playwright/test` does. Files that import it always run in Rust.

```ts
import { test, expect } from 'everytest';
```
