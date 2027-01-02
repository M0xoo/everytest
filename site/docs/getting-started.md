---
title: Getting started
description: Ask your agent to set it up, or install it with one line and write a first test.
---

## Ask your agent

Paste this into your coding agent, in the project you want to test:

```prompt
Set up EveryTest from https://github.com/M0xoo/everytest and read its skill. Then run this project's tests with it, or write a first one if there are none.
```

The [skill](https://github.com/M0xoo/everytest/blob/main/skills/everytest/SKILL.md) tells it how to install EveryTest, run your tests, fix failures and write new tests. To do it yourself, follow the steps below.

## Install

EveryTest runs on macOS and Linux, on Intel, AMD and Arm processors.

The first release is on its way. Until the release this installs a [preview](https://github.com/M0xoo/everytest/releases/tag/preview), in which things will change, and nothing on npm with this name is ours.

```sh
curl -fsSL https://everytest.dev/install.sh | sh
```

This puts `everytest` and its plugins into `~/.everytest/bin`, without `sudo`, and adds that folder to your `PATH`. Open a new terminal, or run the line it shows you. Run it again to update.

On Windows, in PowerShell:

```powershell
irm https://everytest.dev/install.ps1 | iex
```

The programs are not signed for Windows yet, so Windows may warn you before it starts one that you downloaded with a browser.

After the release you can use npm instead in a project with a `package.json`, so that everyone who works on it has the same version. Your editor then knows the types too:

```sh
npm i -D everytest
npx everytest check
```

pnpm, yarn and bun work as well.

The installer also takes one version for everybody, and goes back to an older one. Only the newest preview is kept, so this too is for after the release:

```sh
curl -fsSL https://everytest.dev/install.sh | EVERYTEST_VERSION=0.1.0 sh
```

On Windows, set `$env:EVERYTEST_VERSION = '0.1.0'` first.

Tests run without Node. Only the parts of a Playwright suite that cannot run in Rust yet need it, in version 22.15 or newer.

## Write a first test

A test asks for what it needs by name. These ask for a `terminal` and a `page`:

```ts tests/hello.spec.ts
import { test, expect } from 'everytest';

test('says hello', async ({ terminal }) => {
  await terminal.run('echo "Hello Ada"');
  await expect(terminal.getByText('Hello Ada')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});

test('has a button', async ({ page }) => {
  await page.setContent('<button>Buy milk</button>');
  await expect(page.getByRole('button')).toHaveText('Buy milk');
});
```

Run it:

```out
$ everytest check
  ✓ tests/hello.spec.ts:3 › says hello 15ms
  ✓ tests/hello.spec.ts:9 › has a button 40ms

  2 passed (0.06s)
```

Tests of web pages use Google Chrome, or the browser that Playwright downloaded. If you have neither, the test fails and names the command that downloads one:

```sh
npx playwright install chromium-headless-shell
```

On Linux, `--with-deps` in front of the browser's name also installs the system libraries it needs, with `sudo`.

Add `.everytest/` to your `.gitignore`: it keeps what the next run needs to know about the last one.

## Run a Playwright suite

In a project with Playwright tests, there is nothing to set up:

```sh
cd your-project
everytest check
```

EveryTest reads your `playwright.config.ts` and runs its tests. See [Playwright suites](/docs/playwright/) for what works and what does not yet.

## What you can ask for

| Name | What it is |
|---|---|
| `page` | [A web page](/docs/web/) in a browser |
| `request` | [An API](/docs/api/), without a browser |
| `database` | [An SQLite database](/docs/database/) |
| `terminal` | [A program](/docs/terminal/) in a terminal |
| `android` | [An app](/docs/android/) on an Android emulator or your phone |
| `ios` | [An app](/docs/ios/) in an iPhone or iPad simulator, or on your own device |
| `desktop` | [A Mac, Windows or Linux app](/docs/desktop/) |
| your own | [A plugin](/docs/write-a-plugin/) you write |

One test can ask for several, for example a `page` and an `android` app that talk to the same server.

There is a small project for each in the [examples](https://github.com/M0xoo/everytest/tree/main/examples).

## Install another version, or remove it

These variables go in front of `sh`, for example `curl … | EVERYTEST_VERSION=0.1.0 sh`:

| Variable | What it does |
|---|---|
| `EVERYTEST_VERSION` | Installs this version, the `latest` release or the `preview`, a build of the newest source |
| `EVERYTEST_INSTALL` | Installs into `bin` of this folder instead of `~/.everytest` |
| `EVERYTEST_NO_MODIFY_PATH=1` | Leaves the files of your shell alone |

To remove it, run this, and delete the line that ends in `# everytest` from the file of your shell, such as `~/.zshrc`:

```sh
everytest stop --all
rm -rf ~/.everytest ~/.cache/everytest
```

On Windows, run this in PowerShell, and delete the entry that ends in `.everytest\bin` from your `Path`, which you find in the Start menu under “Edit environment variables for your account”:

```powershell
everytest stop --all
Remove-Item -Recurse -Force "$env:USERPROFILE\.everytest", "$env:USERPROFILE\.cache\everytest"
```

## Build it from source

You need [Rust](https://rustup.rs). `cargo build --release` in a clone of the [repository](https://github.com/M0xoo/everytest) makes `everytest` and its plugins in `target/release`. Keep them in one folder.
