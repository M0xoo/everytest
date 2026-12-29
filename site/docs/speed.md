---
title: Speed
description: What saves time in a run, and what we measured.
---

To see what your own tests spend their time on, [profile a run](/docs/profile/).

## Runs after the first

EveryTest keeps a session ready in the background, so the next run does not start a browser again. It is off in CI. `everytest stop` ends it, and `--no-session` runs without it.

## Share a browser context

Every test gets a fresh browser context. Tests can share one that is reset in between, which saves time, as [the numbers](#what-we-measured) show:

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

One TodoMVC test with one worker, on three machines. Each number is the median of 9 runs:

| Runner | Median on each machine |
|---|---|
| Playwright 1.66.1 | 1.21 s, 1.42 s, 1.57 s |
| EveryTest, first run | 0.31 s, 0.33 s, 0.36 s |
| EveryTest, after that | 0.08 s, 0.09 s, 0.11 s |
| EveryTest, after that, shared context | 0.05 s, 0.06 s, 0.06 s |

The machines were `ubuntu-24.04` runners of GitHub Actions with 2 processors. Measured on 28 December 2026 with Node 24, Chrome Headless Shell 161 and EveryTest at commit `58c1d77`.

To measure it yourself, run this in the EveryTest repository, with an empty folder for the copies of the suite:

```sh
cargo build --release
bench/prepare.sh /tmp/bench
python3 bench/compare.py /tmp/bench "$PWD/target/release/everytest" 9
```
