<h1><picture><source srcset=".github/logo/logo-on-dark.svg" media="(prefers-color-scheme: dark)"><img src=".github/logo/logo-on-light.svg" alt="EveryTest" height="44"></picture></h1>

A test runner for browsers, terminals, phone and desktop apps, APIs, databases and whatever a plugin can reach, made for people and
for coding agents. It runs Playwright test files too, and is written in Rust.

[Website](https://everytest.dev) ·
[Documentation](site/docs/getting-started.md) ·
[Example](#an-example) ·
[Install](#install) ·
[Plugins](#plugins) ·
[Status](#status) ·
[Contributing](CONTRIBUTING.md)

## An example

One test for a web page and one for a terminal ([`examples/shop`](examples/shop)):

```ts
import { test, expect } from 'everytest';

test('places an order', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Email address').fill('ada@example.com');
  await page.getByRole('button', { name: 'Place order' }).click();
  await expect(page.getByRole('status')).toHaveText('Order placed');
});

test('serves its page to curl', async ({ terminal }) => {
  await terminal.run('curl --silent --head localhost:4310');
  await expect(terminal.getByText('200 OK')).toBeVisible();
  await expect(terminal).toHaveExitCode(0);
});
```

```console
$ everytest check
  ✓ order.spec.ts:3 › places an order 166ms
  ✓ order.spec.ts:10 › serves its page to curl 16ms

  2 passed (0.25s)
```

When a test asks for a button that is not there, it says what is:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/images/failure-dark.png">
  <img src=".github/images/failure-light.png" width="860" alt="The same run with a wrong button name. It fails with: no element matches, the closest is button Place order. Below are the line of the test, the steps so far with their times, the page as text, and the command that runs this test again.">
</picture>

## Install

The first release is on its way. Until then, one line installs a [preview](https://github.com/M0xoo/everytest/releases/tag/preview)
on macOS or Linux, and updates it too:

```sh
curl -fsSL https://everytest.dev/install.sh | sh
```

On Windows it is `irm https://everytest.dev/install.ps1 | iex` in PowerShell.

In a project with a `package.json`, `npm i -D everytest` will add it, and `npx everytest check` will run it even without that.
Until the release, nothing on npm with this name is ours. You can also build it with [Rust](https://rustup.rs):

```sh
git clone https://github.com/M0xoo/everytest
cd everytest
cargo build --release
```

`everytest` and its plugins are then in `target/release`. Keep them in one folder, and put that folder on your `PATH`. Then run
it in a project that has Playwright tests, or [write a first test](site/docs/getting-started.md#write-a-first-test):

```sh
cd your-project
everytest check
```

Web tests use the Chromium that Playwright downloaded, or an installed Chrome or Chromium. Projects for Firefox use the Firefox you have installed.

Or let a coding agent do it. Paste this in the project you want to test:

```text
Set up EveryTest from https://github.com/M0xoo/everytest and read its skill.
Then run this project's tests with it, or write a first one if there are none.
```

## What it can test

| A test asks for | and gets | Needs |
|---|---|---|
| `page` | [A web page](site/docs/web.md), with the API of Playwright | Chrome, Chromium or Firefox |
| `request` | [An HTTP API](examples/api), without a page | |
| `terminal` | [A command line program](site/docs/terminal.md), full-screen ones too | |
| `android` | [An Android app](site/docs/android.md), on emulators it starts itself | The Android SDK |
| `ios` | [An iPhone or iPad app](site/docs/ios.md), in simulators of its own | A Mac with Xcode |
| `desktop` | [A Mac, Windows or Linux app](site/docs/desktop.md) | A Mac, Windows, or Linux with Xvfb |
| `database` | An [SQLite](site/docs/database.md), [Postgres](site/docs/postgres.md) or [MySQL](site/docs/mysql.md) database: fill it, ask it, wait for what an app writes | |
| `redis` | [Redis and Valkey](site/docs/redis.md): put keys in, read them, wait for what an app writes | |
| `mongodb` | [MongoDB](site/docs/mongodb.md): add documents, ask for them, wait for what an app writes | |
| `rabbitmq` | [RabbitMQ](site/docs/rabbitmq.md): send messages, and see what an app sends and gets | |
| `kafka` | [Kafka](site/docs/kafka.md): send messages, and wait for what an app sends | |
| `mail` | [E-mail](site/docs/mail.md): catch what an app sends, read it, follow its links | |
| `s3` | [S3 and what speaks like it](site/docs/s3.md): put files in, read them, wait for what an app writes | |
| your own | [Anything a program can drive](site/docs/write-a-plugin.md) | A plugin |

One test can ask for several.

## Coming from Playwright

Run `everytest check` where you run `playwright test`. It reads your `playwright.config.ts` and your test files, and has 26 of the
40 options of `playwright test` 1.66.1. Browsers are Chromium, Chrome and Edge for now.

EveryTest translates the TypeScript of a suite and runs it in Rust, without starting Node. What it cannot translate yet runs in
Node, and the run names each such file, with the line and the reason. [More about Playwright suites](site/docs/playwright.md)

This repository has a suite that [runs under both](compat/playwright/conformance) and compares the verdict of every test.

## Coming from Maestro

`everytest check flow.yaml` runs a flow of Maestro. [More about Maestro flows](#maestro-flows)

## Coming from Appium

`everytest appium` answers Appium's clients in Appium's place, on Android. Tests in any language stay as they are.
[`compat/appium`](compat/appium) compares both servers by what they do to the app.

## For coding agents

- **A failure has what is needed to fix it**, as in the picture above: the closest matches, the steps so far, errors in the page,
  and the page as text. [Read a failure](site/docs/failures.md)
- **A failed test waits where it stopped.** Fix it and run the same command again: it carries on from that step, then runs once
  from the start to be sure. [Fix and carry on](site/docs/carry-on.md)
- **An MCP server** lets an agent run tests, and try steps in a page, terminal or app that stays open.
  [Set it up](site/docs/mcp.md)
- **A [skill](skills/everytest/SKILL.md)** tells an agent how to use all of this.

## Studio

`studio/` is a desktop app for the same tests: the screen as it changes, the steps in plain words or in the code, and a time
line to go back in. A failed step shows what it may have meant, or you pick it on the screen; Studio changes the test and
carries on. [Open a project in it](site/docs/studio.md)

It reads what `everytest check --watch` prints: everything that happens, as lines of JSON. Your own programs can do the same.

## Your own server

A server keeps the runs of a team. On a Linux computer with Docker, a name that leads to it, and ports 80 and 443:

```sh
curl -fsSLO https://raw.githubusercontent.com/M0xoo/everytest/main/container/compose.yml
echo ADDRESS=tests.acme.com > .env
docker compose up --detach
docker compose exec server everytest server link --name Ada
```

The last command prints a link that signs you in as the owner. The rest is in [the server's guide](site/docs/server.md).

## Plugins

A plugin is a program named `everytest-<name>`, in any language. It reads requests as lines of JSON, answers in the same way, and
says what it can do. Its name is what a test asks for, and its actions are the methods:

```ts
test('stores an order', async ({ sqlite }) => {
  await sqlite.run('CREATE TABLE orders (item, state)');
  await sqlite.run('INSERT INTO orders VALUES (?, ?)', ['mug', 'placed']);
  await expect(sqlite).toHaveRow('SELECT * FROM orders WHERE state = ?', ['placed']);
});
```

[Write a plugin](site/docs/write-a-plugin.md) builds this one in Python, JavaScript, Go, Rust or Ruby. The browser, the
terminal, the phones, desktop apps and the database are [plugins](plugins) too.

## Maestro flows

EveryTest reads the flows of [Maestro](https://maestro.dev), without Java and without installing an app of ours on the phone. What
each command does is being compared with Maestro itself, in [`compat/maestro`](compat/maestro); the [changelog](CHANGELOG.md) names
those that are proven to do the same.

```sh
everytest check flow.yaml                        # on the Android device that runs
everytest check --platform ios flows/            # in an iPhone simulator
everytest check -e USER=ada --include-tags smoke flows/
```

A flow with `url:` runs in Chromium. `--device` names a phone; `--exclude-tags`, `config.yaml` with its order of flows,
`runFlow`, `repeat`, `retry`, hooks and JavaScript (`evalScript`, `runScript`, `http`, `output`, `faker`) work too.
A mistake in a flow is reported with its line before anything runs.

Maestro's own flows with both, in turns on one machine: the median of ten rounds, from the start of the command to its end.

| Flows | Maestro 2.14.0 | EveryTest |
| --- | --- | --- |
| 8 on local web pages ([run](https://github.com/M0xoo/everytest/actions/runs/52394284383)) | 34.9 s | 5.7 s |
| 2 of the Wikipedia app, Android 16 emulator ([run](https://github.com/M0xoo/everytest/actions/runs/52849597614)) | 50.7 s | 20.9 s |
| 2 of the Wikipedia app, iPhone 17 Pro simulator ([run](https://github.com/M0xoo/everytest/actions/runs/53037815681)) | 183.6 s | 56.8 s |

Not every flow is faster: on the iPhone, two of our own, `apps` and `device`, take as long as with Maestro.

Not supported: the commands that ask Maestro's paid cloud (`assertWithAI`, `assertNoDefectsWithAI`, `extractTextWithAI`) are an
error. On the web, commands that only phones know are skipped with a warning, `startRecording` writes WebM instead of MP4,
and `doubleTapOn` clicks twice, which is no double click for the page, as with Maestro.

## Documentation

- Start: [getting started](site/docs/getting-started.md), [Playwright suites](site/docs/playwright.md)
- Run and fix: [command line](site/docs/command-line.md), [failures](site/docs/failures.md), [reports](site/docs/reports.md),
  [speed, and how to measure it](site/docs/speed.md), [runs on another machine](site/docs/remote.md)
- Extend: [write a plugin](site/docs/write-a-plugin.md), [write a connection](site/docs/write-a-connection.md),
  [the plugin protocol](site/docs/protocol.md)

## Status

EveryTest is early: version 0.0.1, with no release yet. Options and the plugin protocol may still change. What is missing:

- WebKit. Projects of a config that use it are left out, and the run says so.
- [Some parts of Playwright in Firefox](site/docs/web.md#firefox), such as traces and videos.
- iPhones on Windows.
- Some parts of Playwright in Rust. Files that use them run in Node.

The [changelog](CHANGELOG.md) has what changed.

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how to build and test it, and where things are.
Report security problems [in private](SECURITY.md).

## License

[Apache License 2.0](LICENSE). [NOTICE](NOTICE) lists what comes from other projects.
