---
title: Secrets
description: Give plugins their passwords and keys without writing them down, from the environment or from your password store.
---

> This is new and can still change.

An option of a plugin that nobody should read is written as the name of a secret:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  use: { notesOptions: { user: 'shop', password: { secret: 'NOTES_PASSWORD' } } },
});
```

EveryTest puts the value in right before it opens the plugin, which gets `"password": "…"` like any other text. The value is hidden in everything that EveryTest prints or writes: steps, failures, reports and traces. One shorter than four characters is not hidden, as it would be part of other words.

This works in the options of everything that is a plugin: what you test, reports, and connections in `machines.yml`.

## From the environment

Without anything else, the name is that of an environment variable. If there is none, the test fails and says so.

## From your password store

A plugin can know the values instead. Start from one that works:

```sh
everytest plugin new secrets tools/vault.mjs
everytest plugin check ./tools/vault.mjs file=secrets.json -- NOTES_PASSWORD
```

The names after `--` are secrets it has to know. The check says how long they are, and never what they are.

Name it in the config, with its options if it has any:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  secrets: { plugin: './tools/vault.mjs', file: 'secrets.json' },
});
```

`secrets: 'vault'` is the program `everytest-vault` on your `PATH`. EveryTest asks once, in a terminal, before it runs either of them, and writes your answer to `everytest.lock`. CI, and an agent without a terminal, only run what is in that file.

Your program has the environment that EveryTest was started with, for example for the key of the store. It only starts when a secret is wanted, and each one is asked for once in a run. Connections are opened before there is a config, so their secrets always come from the environment.

## What it answers

`hello` has `"kinds": ["secrets"]` and the action `get`, of the kind `read`. `open` gets `directory`, the folder of the config, and `options`. Then each secret is a call:

```json
{ "id": 3, "method": "call", "session": 2, "action": "get", "params": { "name": "NOTES_PASSWORD" } }
```

```json
{ "id": 3, "result": "correct-horse" }
```

A name it does not know is an error with the code `invalid`. It has 60 seconds, enough for a person to unlock the store. All other messages are in the [plugin protocol](/docs/protocol/).
