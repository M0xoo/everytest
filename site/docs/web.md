---
title: Web pages
description: Test pages in Chromium with the API you know from Playwright.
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

## Videos, pictures and traces

`video`, `screenshot` and `trace` in `use` leave files with the names and types that Playwright gives them, in `test-results`. The browser encodes videos itself, so there is nothing else to install. The trace viewer of Playwright 1.66.1 opens a `trace.zip`.

```ts
use: { video: 'retain-on-failure', trace: 'on-first-retry' }
```
