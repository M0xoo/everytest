---
title: Web pages
description: Test pages in Chromium and Firefox with the API you know from Playwright.
---

## A test

```ts tests/order.spec.ts
import { test, expect } from 'everytest';

test('places an order', async ({ page }) => {
  await page.goto('/cart');
  await page.getByRole('button', { name: 'Place order' }).click();
  await expect(page.getByText('Order placed')).toBeVisible();
});
```

EveryTest uses the Chromium that Playwright downloaded, or an installed Chrome or Chromium. `EVERYTEST_CHROMIUM=/path` names another one.

Actions wait until an element can be used. Checks with `expect` wait until they are met.

## Start your server first

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: { baseURL: 'http://localhost:3000' },
  webServer: { command: 'npm start', url: 'http://localhost:3000' },
});
```

## Firefox

```ts
import { defineConfig, devices } from 'everytest';

export default defineConfig({
  projects: [
    { name: 'chromium', use: devices['Desktop Chrome'] },
    { name: 'firefox', use: devices['Desktop Firefox'] },
  ],
});
```

This runs every test in both. EveryTest drives the Firefox you have installed, not a changed one as Playwright does. `EVERYTEST_FIREFOX=/path` names another one. On Windows projects for Firefox are left out for now, and the run says so. Each test gets a profile that is thrown away, never your own.

What does not work in Firefox yet fails with a message that names it:

- `trace` and `video`, `page.pdf()` and `bypassCSP`
- Dragging with the mouse does not move anything that uses the drag events of HTML, `draggable="true"` for example. The test fails at its next check.

`isMobile` has no effect there, as in Playwright. Routes do not see what service workers ask for; `serviceWorkers: 'block'` keeps them away. `page.on('console')` and `page.consoleMessages()` give what pages log, not the warnings of Firefox itself, which Playwright adds.

## Videos, pictures and traces

`video`, `screenshot` and `trace` in `use` leave files with the names and types that Playwright gives them, in `test-results`. The browser encodes videos itself, so there is nothing else to install. The trace viewer of Playwright 1.66.1 opens a `trace.zip`.

```ts
use: { video: 'retain-on-failure', trace: 'on-first-retry' }
```
