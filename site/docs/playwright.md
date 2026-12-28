---
title: Playwright suites
description: EveryTest runs the suite you have, without changes to your tests.
---

## How they run

Run it in the folder of your `playwright.config.ts`:

```sh
everytest check
```

EveryTest translates the TypeScript of your tests and runs it in Rust, without starting Node. Tests keep importing `@playwright/test`, and `everytest check` takes the [options](/docs/command-line/) of `playwright test`.

## What is missing

- **Browsers:** only Chromium, Chrome and Edge. Projects for Firefox and WebKit are left out, and the run says so.
- **Reports:** `blob` is not there yet, and `html` is a page of our own. A config that names them still runs. See [what there is](/docs/reports/).
- **Commands:** `codegen`, `show-report`, `--ui` and `--debug` are Playwright's own. EveryTest does not have them.

## When Node is still used

Some things cannot be translated yet. They still work, if Node 22.15 or newer is installed:

- A package or helper file that has nothing to do with Playwright, such as a database client, runs in a Node process next to the test.
- A test file that uses a part of Playwright that is not built in Rust yet runs in Node as a whole.

A run says how many files Node had to run, and names the first five with the line and the reason.

## Choose where tests run

Set `EVERYTEST_RUNTIME` to decide yourself:

| Value | What happens |
|---|---|
| `native` | A test file that Node would have to run is an error. Packages and helpers may still use Node |
| `node` | Everything runs in Node. Only `page` and what belongs to it work there, not `terminal`, `android`, `ios` or plugins |

```sh
EVERYTEST_RUNTIME=native everytest check
```

## Import from everytest

`everytest` exports what `@playwright/test` does. Import from it in tests that ask for a `terminal`, an app or a plugin.

```ts
import { test, expect } from 'everytest';
```
