---
title: Command line
description: The options of everytest check, which are those of playwright test.
---

## Choose tests

Name files, a line, or a part of the title:

```sh
everytest check login
everytest check login.spec.ts:12
everytest check --grep "places an order"
```

| Option | What it does |
|---|---|
| `--last-failed` | Only what failed last time |
| `--only-changed` | Only test files that changed since the last commit, or import something that did |
| `--project <name>` | Only these projects and what they depend on |
| `--shard 2/5` | Only one part of all tests, to spread them over machines |
| `--grep-invert <text>` | Leave out tests with this in their title |

## Choose how they run

| Option | What it does |
|---|---|
| `--workers <number>` | How many workers run at once, or a share such as `50%` |
| `--retries <number>` | How often to try a failed test again |
| `--repeat-each <number>` | How often to run every test |
| `--timeout <ms>` | How long a test may take |
| `-x` | Stop after the first failure |
| `--record false` | Keep nothing of this run for [Studio](/docs/studio/) |
| `--isolate false` | Let tests [share a browser context](/docs/speed/) |

`everytest check --help` lists all of them.

## Stop the background session

A session stays ready so that the next run starts faster. To end it:

```sh
everytest stop
```
