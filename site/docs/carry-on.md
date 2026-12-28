---
title: Fix and carry on
description: After a failure, the next run goes on from the step that failed.
---

## How it works

A single test that fails after a second or more waits where it stopped, with its page, fixtures and servers.

1. Fix the test or the app.
2. Run the same command again. The steps already done are not done again.
3. Once the rest passes, the whole test runs once from the start. That run is the one that counts.

## What changed matters

- **You changed the test.** It goes on with the page as it is.
- **You changed the app.** The page is loaded again with what it had stored, and the steps since then are repeated.

## When it starts over

It starts from the beginning, and says why, when carrying on could mislead:

- An earlier step, a hook or another file of the tests was changed.
- The test gets no further.

## Turn it off

```sh
everytest check --continue never
```

It is always off in CI. A waiting test cleans up before the next run, after ten minutes, or on `everytest stop`.
