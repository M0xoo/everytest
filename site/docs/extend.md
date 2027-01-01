---
title: What you can extend
description: Which parts of EveryTest are plugins, how to replace one, and what stays built in.
---

A plugin is a program of its own, in any language, that reads and writes lines of JSON. The plugins that come with EveryTest are found and started like yours and speak the same [messages](/docs/protocol/).

## What a plugin can be

| What it adds | How it is named | Guide |
|---|---|---|
| Something to test, such as a database, a device or a queue | `plugins: { notes: './tools/notes.mjs' }`, and a test asks for `notes` | [Write a plugin](/docs/write-a-plugin/) |
| A report of what happens in a run | `reporter: [{ plugin: './tools/report.mjs' }]` | [Write a report](/docs/write-a-report/) |
| Another format of test files | `formats: ['./tools/cases.mjs']` | [Write a format](/docs/write-a-format/) |
| Where passwords and keys come from | `secrets: './tools/vault.mjs'` | [Secrets](/docs/secrets/) |
| A way to reach another machine | `connection: { plugin: ./tools/tunnel.mjs }` in `machines.yml` | [Write a connection](/docs/write-a-connection/) |
| The way to a machine that a server gave | `machines: server` and a `connection` in `machines.yml` | [The machine of a server](/docs/write-a-connection/#the-machine-of-a-server) |
| Where a server keeps what it knows | `storage: { plugin: ./tools/our-storage.mjs }` in `server.yml` | [Write a storage](/docs/write-a-storage/) |
| Where a server keeps pictures | `files: { plugin: ./tools/our-files.mjs }` in `server.yml` | [Only the files](/docs/write-a-storage/#only-the-files) |
| How people sign in to a server | `sign-in: { acme: { plugin: ./tools/our-sign-in.mjs } }` in `server.yml` | [Write a way to sign in](/docs/write-a-sign-in/) |
| Which CI jobs a server knows without a key | `ci: { acme: { plugin: ./tools/our-ci.mjs } }` in `server.yml` | [Write a way in for CI](/docs/write-a-ci/) |
| A page in Studio, or lines to a failure | `studio: [{ plugin: './tools/tickets.mjs' }]` | [Write a page for Studio](/docs/write-a-studio-page/) |
| An agent that repairs tests | `everytest fix --agent ./tools/our-agent.mjs` | [Write an agent](/docs/write-an-agent/) |
| Machines a server starts for runs | `machines: { plugin: ./tools/our-machines.mjs }` in `server.yml` | [Write a plugin for machines](/docs/write-a-machines-plugin/) |

Each one has an example to start from, and checks that tell you what is missing:

```sh
everytest plugin new fixture tools/notes.mjs
everytest plugin check ./tools/notes.mjs
```

Instead of `fixture`, write `format`, `report`, `secrets`, `connection`, `storage`, `files`, `sign-in`, `ci`, `studio`, `agent` or `machines` for the others.

## What is the same for all of them

- **Where it is.** A path such as `./tools/notes.mjs`, or a name such as `notes`: that is a program called `everytest-notes`, next to `everytest` or on your `PATH`. The one next to `everytest` wins, so give yours a name that none of ours has, or name its path.
- **Its options.** `hello` lists them. EveryTest refuses any other and names the one that was meant.
- **Trust.** EveryTest asks once in a terminal before it runs a program that a file of your project names, on your `PATH` or not, and again when the program changed. The answer goes into `everytest.lock`. Commit it: CI only runs what is in there. `server.yml` is different: whoever starts the server chose its plugins, so it does not ask.
- **Versions.** A plugin you write today works with later versions of EveryTest. [How that works](/docs/protocol/)

## Replace one of ours

Put your program in its place:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  plugins: { terminal: './tools/our-terminal.mjs' },
});
```

This works with `terminal`, `android`, `ios`, `desktop`, `database`, `redis`, `mongodb`, `rabbitmq`, `kafka`, `mail`, `s3`, `chromium` and the report `html`. Each run says which of them your program stands in for. Your program gets the options the team already sets for ours, so its `hello` has to list them, such as `outputFolder` for `html`: an option it does not list is refused.

### Another browser

The browser is a plugin too, called `chromium`, and tests use it through `page`. The least work is to keep ours and stand in between: start `everytest-chromium`, which is next to `everytest`, pass on each line in both directions, and change only what you want.

A browser of your own needs many more actions than any other plugin. An agent gets the whole list from [`read_docs`](/docs/mcp/) with the page `chromium`, and what most of them get is in [`params.rs`](https://github.com/M0xoo/everytest/blob/main/crates/web/src/params.rs). Answer those you do not have with the code `unsupported`: the step that asked for it fails, or the next one if it was about an event such as `console`. Without `watch`, `page.goto()` still works, and answers `null` instead of the response.

```sh
everytest plugin check ./tools/our-browser.mjs
```

This opens a small page of its own in your browser. It fills in a field, clicks, waits, takes a picture, and sees whether two tests are kept apart. It also tries what must fail, such as a click on a button that something covers. It does not try every action, so run your own tests as well. There is no example of a whole browser yet.

## What a plugin cannot do

Only EveryTest decides which test runs when, and whether it passed. A report cannot change a result, and a plugin that a test uses cannot turn a failed test into a passed one: no message has a field for that.

Some plugins are your witness, though. A [format that runs its own tests](/docs/write-a-format/) is the only one who saw them. If something to test answers that a row is there when it is not, a check that asks for the row passes. A connection to another machine carries all that comes back from there, the result as well. Use those you trust.

## What is still built in

| What | Why |
|---|---|
| Choosing, ordering and repeating tests, carrying on, the record of a run | They decide the result, so they stay |
| The reports `list`, `line`, `dot`, `github`, `json`, `junit` and `blob` | They came first. `html` is a plugin like yours. Yours can be used beside them or instead of them |
| The test files of Playwright and Cypress, and Maestro's flows | They came before plugins could do it. Maestro's flows could be a plugin of the kind `format` now, and are not yet |
| The server for [Appium tests](/docs/appium/) | It uses the plugins for Android and the iPhone |
| What `page` can do | It is made for `chromium`. Another program can take that place, and `plugin check` tries the actions that most tests need. The rest is not written down as a guide yet |
