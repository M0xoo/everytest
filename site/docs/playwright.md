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
- **Commands:** `codegen`, `show-report`, `--ui` and `--debug` are Playwright's own. EveryTest does not have them.

## Tests that depend on a pause

In tests that import `@playwright/test`, `expect` looks at a page again after the same pauses as the Playwright version you have installed. The `expect` of `everytest` looks again as soon as the page changes.

Some tests pass only because of such a pause: a field is there before its value has arrived, and the test types too early once the machine is faster. Wait for the value first, and the test no longer depends on the pause:

```ts
const days = page.getByLabel('Days to keep');
await expect(days).toHaveValue('365');
await days.fill('30');
```

## When Node is still used

Some things cannot be translated yet. They still work, if Node 22.15 or newer is installed:

- A package or helper file that has nothing to do with Playwright, such as a database client, runs in a Node process next to the test.
- A test file that uses a part of Playwright that is not built in Rust yet runs in Node as a whole.

A run says how many files Node had to run, and names the first five with the line and the reason.

If your project uses an older Node, name another one for EveryTest:

```sh
EVERYTEST_NODE=/path/to/node everytest check
```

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
