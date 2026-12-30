---
title: everytest.yml
description: One file that says what your tests need, so that they run the same on a laptop, on another machine and in CI.
---

> This is not in a release yet.

Put the file next to your project:

```yaml everytest.yml
sandbox:
  setup:
    run: npm ci
    when: [package-lock.json]
  app:
    run: npm run dev -- --port {port}
    ready: "http://localhost:{port}"
  env:
    BASE_URL: "{app.url}"
  secrets: [STRIPE_TEST_KEY]
```

`everytest check` then copies your project into a folder of its own, sets it up, starts the app, waits until it answers, and runs the tests there. Reports, traces and pictures come back to your project, and files that tests wrote. The record of the run in `.everytest/runs` stays there, so [studio](/docs/studio/) does not show it yet. What `setup` made stays there too, and so does what the app wrote: if tests need a fresh database each time, fill it in a step with `when: always`. Your own `node_modules` and what is running already are not touched.

Tests find the app with the variable you named:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({ use: { baseURL: process.env.BASE_URL } });
```

See whether the file is right, without starting anything:

```sh
everytest sandbox
```

## What it can say

| | |
|---|---|
| `setup` | A command, or a list of them. Each runs once, and again when a file under `when` changes. `when: always` runs it every time |
| `app` | The command that starts your app, and the address that answers when it is ready. `within: 5m` waits longer than the usual minute |
| `services` | What runs beside the app, by name, each with `run` and `ready` like the app |
| `env` | Variables for all of it |
| `secrets` | Names of variables that come from your own environment. Never write a value here |

`{port}` is a free port, another one in every run. The command also gets it as `PORT`. Everywhere else, `{app.port}` and `{app.url}` stand for that of the app, and `{queue.url}` for that of the service `queue`.

With a fixed port such as `http://localhost:3000`, two runs at once get in each other's way: the second one stops and says so.

Files that Git ignores are not copied.

## What tests see

Your tests and the app get the variables under `env` and `secrets`, and those that programs need to run at all, such as `PATH` and `HOME`. Of everything else that is set on your computer they see nothing.

The values of secrets show as `•••` in the output, in reports, traces and names of files. They are not hidden in pictures and videos, nor when they are shorter than 4 characters. Use keys made for tests.

> A folder of its own keeps runs apart. It is no wall: tests run with your rights and can read your other files. Do not run code there that you do not trust.

## With a Playwright config

`webServer` works as before, with this file or without it.
