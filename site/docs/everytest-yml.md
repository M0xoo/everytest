---
title: everytest.yml
description: One file that says what your tests need, so that they run the same on a laptop, on another machine and in CI.
---

> This is new and can still change.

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

`everytest check` then copies your project into a folder of its own, sets it up, starts the app, waits until it answers, and runs the tests there. Reports, traces and pictures come back to your project, and files that tests wrote. So does the record of the run, and [studio](/docs/studio/) shows it like any other. What `setup` made stays there too, and so does what the app wrote: if tests need a fresh database each time, fill it in a step with `when: always`. Your own `node_modules` and what is running already are not touched.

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
| `services` | What runs beside the app, by name: [a server from an image](#services), or a command with `run` and `ready` like the app |
| `env` | Variables for all of it |
| `secrets` | Names of variables that come from your own environment. Never write a value here |

`{port}` is a free port, another one in every run. The command also gets it as `PORT`. Everywhere else, `{app.port}` and `{app.url}` stand for that of the app, and `{queue.url}` for that of the service `queue`. The address has the name that `ready` has, such as `localhost`, and no path.

With a fixed port such as `http://localhost:3000`, two runs at once get in each other's way: the second one stops and says so.

Files that Git ignores are not copied.

## Services

```yaml
sandbox:
  services:
    db: { postgres: 17, setup: schema.sql }
    cache: { redis: 8 }
    files: s3
  app:
    run: npm start
    ready: "http://localhost:{port}"
  env:
    DATABASE_URL: "{db.url}"
    REDIS_URL: "{cache.url}"
```

EveryTest starts them with Docker or Podman before `setup`, and ends them after the run. There are `postgres`, `mysql`, `mariadb`, `redis`, `mongodb`, `rabbitmq` and `kafka`, each with its version, and `s3`. Instead of a version, you can name an image: `postgres: "pgvector/pgvector:pg17"`. For databases with SQL, `setup` names a file with statements that run first, or a list of files.

`{db.url}` is the whole address, with the password. Its parts are `{db.host}`, `{db.port}`, `{db.user}`, `{db.password}` and `{db.name}`, the name of the database or bucket. EveryTest hides the password in what it prints. The address begins as that kind of server has it, such as `amqp://` for `rabbitmq`.

Some have more to tell: `{queue.management}` is where the management plugin of a `rabbitmq` called `queue` is. Any action of the plugin works like that if it reads something, needs nothing and answers with a text.

They are new and empty in every run, and all tests of a run share them. So a command under `setup` that fills them needs `when: always`. If each test needs a clean database, use the fixture of [Postgres](/docs/postgres/) or another service instead.

A service with `run` and `ready` is a program of the project. It starts after `setup`, together with the app.

Any other service is a plugin: `db: { plugin: ./tools/db.mjs }`, with its options beside it. It needs [an action](/docs/write-a-plugin/) `address`, which answers where the server is. It ends its server when its session closes or its stdin ends.

With `machine`, they run beside it, on the computer where you start the tests. What runs in the machine reaches their ports as if they were its own, also with the network off, and no other port of that computer. With `--on` and a machine, they do not start yet.

## What tests see

Your tests and the app get the variables under `env` and `secrets`, and those that programs need to run at all, such as `PATH` and `HOME`. Of everything else that is set on your computer they see nothing.

The values of secrets show as `•••` in the output, in reports, traces and names of files. They are not hidden in pictures and videos, nor when they are shorter than 4 characters. Use keys made for tests.

> A folder of its own keeps runs apart. It is no wall: tests run with your rights and can read your other files. Do not run code there that you do not trust.

## A machine for each run

```yaml everytest.yml
sandbox:
  machine: vm
  setup:
    - run: apt-get update && apt-get install -y curl ca-certificates
      when: [.nvmrc]
    - run: curl -fsSL https://nodejs.org/dist/v22.24.0/node-v22.24.0-linux-x64.tar.gz | tar xz -C /usr/local --strip-components=1
      when: [.nvmrc]
    - run: npm ci
      when: [package-lock.json]
```

With `machine: vm`, every run gets a small Linux machine of its own, and nothing of it stays when the run ends. It works on Linux with an x86_64 processor and virtualization, which means that you may use `/dev/kvm`. Anywhere else the run stops and says why. It never goes on in a mere folder instead. `everytest sandbox` tells you beforehand.

The machine is a bare Ubuntu 24.04, so `setup` installs what you need, Node and browsers too. EveryTest does that once and keeps the result, until a file under `when` changes. The next runs start from there.

Tests in it do not see your files, your variables, other runs, or what listens on your computer and in your network. They reach the internet over TCP; other UDP than for names, and IPv6, do not work.

Say more about it like this:

```yaml
sandbox:
  machine: { plugin: vm, memory: 4096, network: [registry.npmjs.org] }
```

| | |
|---|---|
| `processors`, `memory`, `disk` | 2 processors, 2048 MB and 16384 MB if you do not say |
| `processes` | How many programs and threads at once: 4096 |
| `minutes` | How long it may run: 60. The setup, when there is one, counts for itself |
| `network` | `off`, or the only names it may reach, which counts for the setup too |
| `may-leave` | How many MB it may send: 1024 |

A run that reaches a limit says which one. When `minutes` are over, the run ends without a result, and no test counts as failed for it.

What the setup writes to its disk stays on your computer with it, a key too if a command saves one there. That can be 4 GB for one project with a browser: the disk, and the memory of the machine that is ready to go on. What no run has used for 7 days is removed. EveryTest keeps 10 of these at most, and 20 GB of them together.

The machine costs some time in each run, most of it at the start. We ran `everytest check` with 100 short tests of a page and one worker, in turns in the machine and in the folder you get without `machine`:

| | In a folder | In the machine |
|---|---|---|
| The whole command | 6.2 s | 8.2 s |
| All 100 tests | 6.0 s | 6.9 s |
| The first test | 78 ms | 483 ms |

Tests 1 to 25 took 42 % longer in the machine, and tests 51 to 100 took 3 to 4 % longer. Each number is the median of 8 runs, with the setup done before. The computer was an `ubuntu-24.04` runner of GitHub Actions with 4 processors (AMD EPYC 9V74), and the machine had as many, with 6144 MB. Node was 22.24 in the machine and 24 outside. Measured on 2 January 2027 with EveryTest at commit `7454654`.

With `everytest check --on box`, the machine starts on [that computer](/docs/remote/) instead of yours, and what is kept of the setup stays there. That computer needs `/dev/kvm`, and nothing else.

Where there is Docker or Podman, a container can take its place, also on a Mac:

```yaml
sandbox:
  machine: { plugin: container, image: "node:24" }
```

The image is yours to choose, and needs `sh`, `tar` and `gzip`. The setup runs in it once and is kept, as for the machine, for the last five setups; `docker image ls everytest-kept` shows them. `processors`, `memory`, `processes` and `minutes` are as above. `network` is `on` or `off`: with `on`, tests reach all that your computer reaches. A container cannot hold `disk` and `may-leave`, so it refuses them. With `network: on` and Docker, they reach a [service](#services) straight; with `off`, EveryTest passes on each question, which takes longer. It keeps tests from your files, but shares the kernel with your computer. Code that means harm belongs in `vm`.

`plugin` can also be the path of a plugin of your own, which starts machines in another way, on your computer only. [Write a sandbox](/docs/write-a-sandbox/) says how.

## Write it for a project you do not know

This works for a person and for a coding agent. Take every value from a file of the project, not from memory.

1. **Read what CI does**: `.github/workflows`, `.gitlab-ci.yml`, or the like. It has the commands that work on an empty computer, in the right order. Then the README, the scripts in `package.json`, and `webServer` in a Playwright config.
2. **`setup`** is all that comes before the start: install, build, fill the database. Give each command the files that it reads as `when`: the lock file for the install, the schema for the database. A build reads the sources, so it has `when: always`.
3. **`app`** is the start command, which must stay in the foreground: no `&`, no `docker compose up -d`. Find out how the app takes its port. For a flag, write `npm start -- --port {port}`; for a variable of its own, `SHOP_PORT={port} npm start`; if it reads `PORT`, just `npm start`, with `{port}` in `ready`.
4. **`ready`** is an address that only answers when the app can work. It is asked again and again until it does. Any status from 200 to 403 counts, so a page that asks for a login is fine.
5. **`services`** are the servers that the app talks to. For a database or a queue, write [its word and version](#services), the same version as in CI or `compose.yml`: `db: { postgres: 17 }`. It starts before `setup`, empty in every run, so the command that makes the tables has `when: always`. A program of the project's own gets `run` and `ready`, with a `{port}` of its own. It starts after `setup`, at the same moment as the app, so an app that ends when it is not there yet has to wait for it in `run`. Pass the addresses on under `env`, like `DATABASE_URL: "{db.url}"`.
6. **`env`** has what the setup and the app need. `.env.example` often lists it. A file `.env` that Git ignores is not copied, so what the app needs from it goes here. The tests need `{app.url}` under the name that they read: look for `baseURL` in the Playwright config.
7. **`secrets`** has the names of those that are keys or passwords. Never copy a value into the file, not even one that you found in `.env`. EveryTest does not read `.env`: whoever starts the run sets them, in the terminal or in CI. In a terminal, `set -a; . ./.env; set +a` sets all that `.env` has.

Then see whether it is right, in this order:

```sh
everytest sandbox
everytest check one.spec.ts
```

The first starts nothing. It names each line that is wrong and what to write instead, and each secret that is not set. The second does the setup and starts the app. If one of them fails, you see its last output: fix that line, and leave the others as they are. When one test passes, run them all, twice: if the second run fails, a test changed the data, and the step that fills it needs `when: always`.

If the config of the tests is not in the folder of the project, name it, as CI does: `everytest check -c e2e/playwright.config.ts`.

## With a Playwright config

`webServer` works as before, with this file or without it.
