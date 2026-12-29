---
title: What you can extend
description: Which parts of EveryTest are plugins, how to replace one, and what stays built in.
---

A plugin is a program of its own, in any language, that reads and writes lines of JSON. The plugins that come with EveryTest are found and started like yours and speak the same [messages](/docs/protocol/).

## What a plugin can be

| What it adds | How it is named | Guide |
|---|---|---|
| Something to test, such as a database, a device or a queue | `plugins: { mail: './tools/mail.mjs' }`, and a test asks for `mail` | [Write a plugin](/docs/write-a-plugin/) |
| A report of what happens in a run | `reporter: [{ plugin: './tools/report.mjs' }]` | [Write a report](/docs/write-a-report/) |
| Another format of test files | `formats: ['./tools/cases.mjs']` | [Write a format](/docs/write-a-format/) |
| Where passwords and keys come from | `secrets: './tools/vault.mjs'` | [Secrets](/docs/secrets/) |
| A way to reach another machine | `connection: { plugin: ./tools/tunnel.mjs }` in `machines.yml` | [Write a connection](/docs/write-a-connection/) |
| Where a server keeps what it knows | `store: { plugin: ./tools/our-store.mjs }` in `server.yml` | [Write a store](/docs/write-a-store/) |
| How people sign in to a server | `sign-in: { acme: { plugin: ./tools/our-sign-in.mjs } }` in `server.yml` | [Write a way to sign in](/docs/write-a-sign-in/) |
| Machines a server starts for runs, and CI jobs it knows without a key | `machines` and `ci` in `server.yml` | [Their messages](/docs/server/), without an example or checks yet |

Each one has an example to start from, and checks that tell you what is missing:

```sh
everytest plugin new fixture tools/mail.mjs
everytest plugin check ./tools/mail.mjs
```

Instead of `fixture`, write `format`, `report`, `secrets`, `connection`, `store` or `sign-in` for the others.

## What is the same for all of them

- **Where it is.** A path such as `./tools/mail.mjs`, or a name such as `mail`: that is a program called `everytest-mail`, next to `everytest` or on your `PATH`.
- **Its options.** `hello` lists them. EveryTest refuses any other and names the one that was meant.
- **Trust.** EveryTest asks once before it runs a program that a file of your project names, and again when the program changed. CI only runs what is in `everytest.lock`. `server.yml` is different: whoever starts the server chose its plugins, so it does not ask.
- **Versions.** A plugin you write today works with later versions of EveryTest. [How that works](/docs/protocol/)

## Replace one of ours

Put your program in its place:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  plugins: { terminal: './tools/our-terminal.mjs' },
});
```

This works with `terminal`, `android`, `ios`, `desktop`, `database`, `chromium` and the report `html`. Each run says which of them your program stands in for.

## What a plugin cannot do

Only EveryTest decides which test runs when, and whether it passed. A report cannot change a result, and a plugin that a test uses cannot turn a failed test into a passed one: no message has a field for that.

Some plugins are your witness, though. A [format that runs its own tests](/docs/write-a-format/) is the only one who saw them. If something to test answers that a row is there when it is not, a check that asks for the row passes. A connection to another machine carries all that comes back from there, the result as well. Use those you trust.

## What is still built in

| What | Why |
|---|---|
| Choosing, ordering and repeating tests, carrying on, the record of a run | They decide the result, so they stay |
| The reports `list`, `line`, `dot`, `github`, `json`, `junit` and `blob` | They came first. `html` is a plugin like yours. Yours can be used beside them or instead of them |
| Playwright's test files and Maestro's flows | They came first. Maestro's flows could be a plugin of the kind `format` now, and are not yet |
| What `page` can do | It is made for `chromium`. Another program can take that place, but what it has to answer is not written down yet |
