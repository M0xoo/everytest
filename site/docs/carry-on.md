---
title: Fix and carry on
description: After a failure, the next run goes on from the step that failed.
---

## How it works

Run one test, by its file and line:

```sh
everytest check checkout.spec.ts:3
```

If it took a second or more to get to the step that fails, the test waits there, with its page, fixtures and servers. The report says so:

```out
  It waits where it stopped, for ten minutes: this command carries on from there.
```

1. Fix the test or the app.
2. Run the command after `Run it again:`. If you ran the test with options such as `--timeout`, add them again, or it starts over. The steps already done are not done again.
3. Once the rest passes, the whole test runs once from the start. That run is the one that counts.

Pictures, videos and traces that the test asks for are written when it stops, and again when it was carried on.

```out
  Carried on from where the test stopped, which saved 1.7s:
  ✓ checkout.spec.ts:3 › places an order 20ms
  It passes from there on. Now the whole test from the start, which is the run that counts:
  ✓ checkout.spec.ts:3 › places an order 1.3s

  1 passed (1.69s)
```

## What changed matters

- **You changed the test.** It goes on with the page as it is.
- **You changed the app.** The page is loaded again with what it had stored, and the steps since then are repeated.
- **You changed both.** It first goes on with the page as it is. If the test still fails, the page is loaded again.

## When the server has to start again

Some servers only show a change after a restart. If the test still stops at the same step, and a file next to the server has changed, EveryTest restarts the `webServer` it started, loads the page again and repeats the steps since:

```out
  It stopped at the same step again, so `npm start` is restarted.
  Carried on with the app as it is now, and 2 steps done again, which saved 1.7s:
```

- A server that was already running is not restarted. Do that yourself.
- A server that keeps logins or orders only in memory loses them. The test then starts over.

## When it fails after carrying on

This failure is not proof yet: the test did not run from the start. It can come from what was there before:

- **You changed the test and the app.** The page can still be the old one.
- **You changed the app.** Steps since the last load are done twice, so there can be two orders instead of one.

Run it from the start before you change anything else:

```sh
everytest check checkout.spec.ts:3 --continue never
```

The other way round, a test can pass when carried on and fail from the start. Then look for what an earlier run left behind, such as an order in the database.

## When it starts over

It starts from the beginning, and says why, when carrying on could mislead:

- An earlier step, a hook, the config, another file of the tests or the code around the test was changed. If its line moved too, run it by the new line.
- The command has other options, or you ran something else in this folder in between. You can carry on from another terminal window.
- The test stops at the same step again.
- The test fails further on, after steps were done again. An order made twice, for example, can be the reason.
- You changed the app, and the test uses more than one page, a terminal, a phone or another plugin.

## With several tests

A run of several tests keeps none of them. Every failure ends with a line `Run it again:`, which is the command for that test alone.

## Turn it off

```sh
everytest check --continue never
```

`--continue always` also keeps a test that got to the failure in less than a second. Nothing is kept in CI. A waiting test cleans up before the next run, after ten minutes, or on `everytest stop`. Until then its `webServer` keeps its port.
