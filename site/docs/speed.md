---
title: Speed
description: What makes runs fast, and how to make them faster.
---

## Runs after the first

EveryTest keeps a session ready in the background, so the next run does not start a browser again. It is off in CI. `everytest stop` ends it, and `--no-session` runs without it.

## Share a browser context

Every test gets a fresh browser context. Tests can share one that is reset in between, which is faster:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: { isolate: false },
});
```

Or for one run:

```sh
everytest check --isolate false
```

## What we measured

One test of the TodoMVC suite, with one worker on a GitHub Actions runner:

| Runner | Median |
|---|---|
| Playwright | 1.57 s |
| EveryTest, first run | 0.36 s |
| EveryTest, after that | 0.11 s |
| EveryTest, shared context | 0.06 s |

The script is in `bench`.
