---
title: Playwright suites
description: Which command to change, what runs, and what does not yet.
---

## Change one command

Where you ran `npx playwright test`, run this, in the folder of your `playwright.config.ts`:

```sh
everytest check
```

26 of the 40 options of `playwright test` 1.66.1 are there, with the same names. With them, a script or a CI job only changes its first words:

| Before | Now |
|---|---|
| `npx playwright test` | `everytest check` |
| `npx playwright test cart --grep "places an order"` | `everytest check cart --grep "places an order"` |
| `npx playwright test --shard 2/5 --retries 2` | `everytest check --shard 2/5 --retries 2` |

[All options](/docs/command-line/)

## What runs unchanged

The config and the tests stay as they are, and keep importing `@playwright/test`:

```ts playwright.config.ts
import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  use: { baseURL: 'http://localhost:3000' },
  webServer: { command: 'npm start', url: 'http://localhost:3000' },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
});
```

```ts tests/cart.spec.ts
import { test, expect } from '@playwright/test';

test('places an order', async ({ page }) => {
  await page.goto('/cart');
  await page.getByRole('button', { name: 'Place order' }).click();
  await expect(page.getByText('Order placed')).toBeVisible();
});
```

EveryTest translates the TypeScript and runs it in Rust, without starting Node. That covers:

- **Tests:** fixtures of your own, hooks, groups, tags, retries, and projects that depend on others.
- **Pages:** locators, frames, pop-ups, dialogs, downloads, uploads, the clock and stored sign-ins.
- **Network:** mocked answers, HAR files, web sockets, and requests with `request`.
- **Checks:** `expect` with its waiting, soft checks, screenshots to compare and ARIA snapshots.
- **What is kept:** videos, screenshots and traces.

## What we compared

| What | Same result | Same effect |
|---|---|---|
| Our suite of tests that pass, fail, are skipped or flaky | 251 of 251 | not checked |
| Our suite with one file for each feature it covers | 190 of 190 | only files: no difference |

These are our own tests, with Playwright 1.66.1 and its Chromium on Ubuntu 24.04, in [this run](https://github.com/M0xoo/everytest/actions/runs/52397588288) of 28 December 2026. They run again on every change. Suites of other projects are not in these numbers.

- **Same result:** passed, failed, flaky, skipped or not run, as Playwright says. For the second suite, every attempt counts.
- **Files:** the pictures, videos, traces and other attachments that a few of these attempts leave have the same names and types. What is in them was not compared, nor what the app under test received.

## What does not run yet

- **Browsers:** only Chromium, Chrome and Edge. Projects for Firefox and WebKit are left out, and the run says so.
- **Reports:** `html` is a page of our own, which opens without a server, so `host` and `port` do nothing. For Playwright's, write a `blob` and give it to `playwright merge-reports`. See [what there is](/docs/reports/).
- **Commands:** `codegen` and `show-report` are Playwright's own. EveryTest does not have them.
- **Options:** these are an error: `--add-reporter`, `--browser`, `--debug`, `--last-failed-file`, `--run-agents`, `--shuffle`, `--test-list`, `--test-list-invert`, `--trace`, `--tsconfig`, `--ui`, `--ui-host`, `--ui-port` and `--update-source-method`.

- **`networkidle`:** it follows Playwright's rule if the word is in the test file or in a file of your project that the test imports. If only an installed package asks for it, after the page began to load, the browser says when the network is quiet. A stream of events then keeps it busy.

### Electron apps

Tests that start an app with `_electron` run as they are:

```ts
import { _electron as electron, test, expect } from '@playwright/test';

test('adds a task', async () => {
  const app = await electron.launch({ args: ['app'] });
  const window = await app.firstWindow();
  await window.getByLabel('New task').fill('Buy milk');
  await window.getByRole('button', { name: 'Add' }).click();
  await expect(window.getByText('Buy milk')).toBeVisible();
  await app.close();
});
```

On a Mac the app's windows stay invisible and do not take the focus. On Linux they are visible: start the tests with `xvfb-run` to keep them off your screen, or if there is none. There is a whole project in [examples/electron](https://github.com/M0xoo/everytest/tree/main/examples/electron).

### Tests that depend on a pause

In tests that import `@playwright/test`, `expect` looks at a page again after the same pauses as the Playwright version you have installed. The `expect` of `everytest` looks again as soon as the page changes.

Some tests pass only because of such a pause: a field is there before its value has arrived, and the test types too early once the machine is faster. Wait for the value first, and the test no longer depends on the pause:

```ts
const days = page.getByLabel('Days to keep');
await expect(days).toHaveValue('365');
await days.fill('30');
```

### When Node is still used

Some things cannot be translated yet. They still work, if Node 22.15 or newer is installed:

- A package or helper file that has nothing to do with Playwright, such as a database client, runs in a Node process next to the test.
- A test file that uses a part of Playwright that is not built in Rust yet runs in Node as a whole.

A run says how many files Node had to run, and names the first five with the line and the reason.

If your project uses an older Node, name another one for EveryTest:

```sh
EVERYTEST_NODE=/path/to/node everytest check
```

### Choose where tests run

Set `EVERYTEST_RUNTIME` to decide yourself:

| Value | What happens |
|---|---|
| `native` | A test file that Node would have to run is an error. Packages and helpers may still use Node |
| `node` | Everything runs in Node. Only `page` and what belongs to it work there, not `terminal`, `android`, `ios` or plugins |

```sh
EVERYTEST_RUNTIME=native everytest check
```

## Go further

`everytest` exports what `@playwright/test` does. Import from it in tests that ask for a `terminal`, an app or a plugin.

```ts
import { test, expect } from 'everytest';
```
