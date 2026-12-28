---
title: Getting started
description: Ask your agent to set it up, or build it and run your tests yourself.
---

## Ask your agent

Paste this into your coding agent, in the project you want to test:

```prompt
Set up EveryTest from https://github.com/M0xoo/everytest and read its skill. Then run this project's tests with it, or write a first one if there are none.
```

The [skill](https://github.com/M0xoo/everytest/blob/main/skills/everytest/SKILL.md) tells it how to build EveryTest, run your tests, fix failures and write new tests. To do it yourself, follow the steps below.

## Build it

The first release is on its way. Until then, you build EveryTest from source. You need [Rust](https://rustup.rs) for that.

```sh
git clone https://github.com/M0xoo/everytest
cd everytest
cargo build --release
```

This makes `everytest` and its plugins in `target/release`. Keep them in one folder, or put that folder on your `PATH`.

## Run a Playwright suite

In a project with Playwright tests, there is nothing to set up:

```sh
cd your-project
everytest check
```

EveryTest reads your `playwright.config.ts` and runs the tests as they are. See [Playwright suites](/docs/playwright/).

## Write a first test

A test asks for what it needs by name. This one asks for a `terminal`:

```ts tests/hello.spec.ts
import { test, expect } from 'everytest';

test('says hello', async ({ terminal }) => {
  await terminal.run('echo "Hello Ada"');
  await expect(terminal.getByText('Hello Ada')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});
```

A config says where your tests are:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({ testDir: 'tests' });
```

Run it:

```out
$ everytest check
  ✓ tests/hello.spec.ts:3 › says hello 21ms

  1 passed (0.03s)
```

## What you can ask for

| Name | What it is |
|---|---|
| `page` | [A web page](/docs/web/) in a browser |
| `request` | [An API](/docs/api/), without a browser |
| `database` | [An SQLite database](/docs/database/) |
| `terminal` | [A program](/docs/terminal/) in a terminal |
| `android` | [An app](/docs/android/) on an Android emulator |
| `ios` | [An app](/docs/ios/) in an iPhone or iPad simulator |
| `desktop` | [A Mac or Windows app](/docs/desktop/), in the background |
| your own | [A plugin](/docs/write-a-plugin/) you write |

One test can ask for several, for example a `page` and an `android` app that talk to the same server.

There is a small project for each in the [examples](https://github.com/M0xoo/everytest/tree/main/examples).
