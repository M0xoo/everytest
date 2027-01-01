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
| `--grep-invert <text>` | Leave out tests with this in their title. Both take regular expressions, and capitals make no difference. `/Order/` minds them |
| `--test-list <file>` | Only the tests in this file, one a line: `[project] › tests/login.spec.ts › title`. Project and title may be left out. `--test-list-invert` leaves them out |

## Choose how they run

| Option | What it does |
|---|---|
| `--workers <number>` | How many workers run at once, or a share such as `50%` |
| `--fully-parallel` | Run the tests of one file [at once too](#run-tests-side-by-side) |
| `--retries <number>` | How often to try a failed test again |
| `--repeat-each <number>` | How often to run every test |
| `--timeout <ms>` | How long a test may take |
| `--device <id>` | Run on this phone or emulator, or on several with commas between them |
| `--headed` | Show the browser |
| `--debug` | [Stop before each step](#go-step-by-step), and show the browser |
| `--ui` | Open the project in [Studio](/docs/studio/) |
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

## Go step by step

With `--debug`, a test stops before each step and shows its line:

```sh
everytest check tests/shop.spec.ts --debug
```

Press Enter to do that step, or enter `c` to go on to the end of the test. The browser is open meanwhile, so you can look around in it. Tests run one after the other, without a time limit, and the run ends at the first failure. Steps that wait, such as `toBeVisible()`, give up as they always do.

`PWDEBUG=1` does the same. `await page.pause()` in a test stops there, also after `c`. None of this goes with `--on`, as it needs a terminal on the computer that runs the tests.

## Run tests side by side

Without an option, test files run at once, with half as many workers as the computer has processors. The tests in one file run one after the other.

```sh
everytest check --workers 4
everytest check --fully-parallel
```

`workers` and `fullyParallel` in the config do the same for every run. A file can also choose for itself:

```ts tests/shell.spec.ts
import { test, expect } from 'everytest';

test.describe.configure({ mode: 'parallel' });

test('counts lines', async ({ terminal }) => {
  await terminal.run('seq 1 3 | wc -l');
  await expect(terminal.getByText('3')).toBeVisible();
});

test('shows the end', async ({ terminal }) => {
  await terminal.run('seq 1 3 | tail -n 1');
  await expect(terminal.getByText('3')).toBeVisible();
});
```

Tests that run at once cannot share variables, and `beforeAll` runs once in every worker that needs it. For tests that build on each other, use `mode: 'serial'`: they run in order in one worker, the rest is left out after a failure, and a retry starts again with the first.

To spread a run over several machines, give each one its part:

```sh
everytest check --shard 1/3
```

Tests that run one after the other stay on the same machine, so with `--fully-parallel` the parts are closer in size.

## See what took long

`everytest profile` says what the time of the last run [went on](/docs/profile/).

## See why a test fails, and prove its repair

`everytest case` says all that is known about a failed test, and `everytest prove` whether its repair [still checks what it did before](/docs/prove/). `everytest fix` has an agent [write the repair](/docs/fix/).

## Stop the background session

A session stays ready so that the next run does not start a browser again. [What that saves](/docs/speed/#what-we-measured) It ends after ten minutes without a run. To end it now, in the folder of the project:

```sh
everytest stop
```

`everytest stop --all` ends the sessions of every folder. Both say which sessions they ended.
