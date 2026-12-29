---
title: Command line
description: The options of everytest check. They have the names of those of playwright test.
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
| `--last-failed-file <file>` | Where the last failures are kept |
| `--only-changed` | Only test files that changed since the last commit, or import something that did. `--only-changed main` compares with a branch |
| `--list` | Print the tests without running them |
| `--project <name>` | Only these projects and what they depend on |
| `--shard 2/5` | Only one part of all tests, to spread them over machines |
| `--grep-invert <text>` | Leave out tests with this in their title. Both take regular expressions |
| `--test-list <file>` | Only the tests in this file, one a line: `[project] › tests/login.spec.ts › title`. Project and title may be left out. `--test-list-invert` leaves them out |

## Choose how they run

| Option | What it does |
|---|---|
| `--workers <number>` | How many workers run at once, or a share such as `50%` |
| `--retries <number>` | How often to try a failed test again |
| `--repeat-each <number>` | How often to run every test |
| `--timeout <ms>` | How long a test may take |
| `--headed` | Show the browser |
| `--add-reporter <names>` | [Reports](/docs/reports/) beside those of the config |
| `--browser <name>` | The browser, for a config without projects |
| `--tsconfig <file>` | One tsconfig for all files, instead of the nearest one of each |
| `--trace <when>` | When to record a trace, such as `on` or `retain-on-failure` |
| `--shuffle <seed>` | Run the tests in a random order. The same seed gives the same order; without one, the run prints it |
| `--update-snapshots` | Write the snapshots that differ |
| `--continue never` | Run from the start, and do not [keep a failed test](/docs/carry-on/) |
| `--no-session` | Start from scratch and leave nothing running |
| `-x` | Stop after the first failure |
| `--record false` | Keep nothing of this run for [Studio](/docs/studio/) |
| `--record pictures` | Keep a picture of the screen after every step too, which takes longer. Tests that run in Node have none |
| `--isolate false` | Let tests [share a browser context](/docs/speed/) |

`everytest check --help` lists all of them. `everytest test` is the same command.

## Stop the background session

A session stays ready so that the next run does not start a browser again. [What that saves](/docs/speed/#what-we-measured) It ends after ten minutes without a run. To end it now, in the folder of the project:

```sh
everytest stop
```

`everytest stop --all` ends the sessions of every folder. Both say which sessions they ended.
