---
title: Write a format
description: Run test files in a format of your own. A plugin writes each as TypeScript, and failures show the lines of the original.
---

> This is not in a release yet.

A format is a plugin that takes test files EveryTest does not know, such as tables, sentences or flows of another tool, and writes each as a test in TypeScript. From there on they are tests like all others: they run at once, fail with the same details, and show in every report. Failures name the line of your file, not of what was made from it.

## Start from one that works

```sh
everytest plugin new format tools/cases.mjs
everytest plugin check ./tools/cases.mjs -- tests/sums.cases
```

The first command writes a plugin in JavaScript that makes a test of each line such as `2 + 3 = 5`. The second one checks that it does all that EveryTest needs, with a file of yours.

Name it in the config:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  formats: ['./tools/cases.mjs'],
});
```

With options it is `{ plugin: './tools/cases.mjs', strict: true }`. A plugin can be in any language: see [where it is and who may run it](/docs/extend/).

## The messages

`hello` has `"kinds": ["format"]`. `open` gets `directory`, the folder of the config, and `options`. Then come these actions, as `call`:

| Action | When | It gets | It answers |
|---|---|---|---|
| `claims` | Once in each run | `files`: every file in the folders with tests (`testDir` in the config) that git does not ignore, with its whole path | `files`: those that are yours |
| `translate` | Before the tests start, for each of them that changed | `file`, its `source`, and `imported` | See below |
| `modules` | Once in each run, if `hello` lists it | Nothing | The code of modules by their name |

What an action gets is in `params` itself, not in `args`, and `hello` lists each of these actions with the kind `read`:

```json
{ "id": 4, "method": "call", "session": 1, "action": "translate", "params": { "file": "/shop/tests/sums.cases", "source": "1 + 1 = 2\n", "imported": false } }
```

`translate` answers with:

| Field | What it is |
|---|---|
| `code` | The test file, in TypeScript |
| `lines` | For each line of `code`, the line of your file it stands for. Your file begins with line 1 |
| `tests` | How many tests `code` declares |
| `errors` | What is wrong with the file, each with `message`, `line` and `column`. Nothing runs then |
| `imports` | Files in your format that `code` imports. Each is translated as well, with `"imported": true`, and needs no test |
| `read` | Other files you read for this. The answer is kept until the file or one of these changes |

`code` can import `everytest` and files by their path, seen from your file. It can also import `format:steps` if `modules` answers `{ "steps": "export …" }`: a place for what all your tests share.

## A format that runs its own tests

Some formats cannot be written as TypeScript, because a program of their own has to run them. Such a plugin lists the actions `claims`, `collect` and `run` in `hello`, and no `translate`. `run` is of the kind `act`. EveryTest still decides which test runs when and in which worker, tries again, and writes the reports.

`collect` gets what `translate` gets, and answers with `tests`, `errors`, `read` and `goes_on`. Each test has:

| Field | What it is |
|---|---|
| `title`, `line` | Its name, and where it is in your file. Two tests with the same titles need different ones |
| `suites` | The titles around it, from the outside in. It may be missing, as all below |
| `tags` | Its tags |
| `retries`, `timeout` | What it asks for, instead of what the config says. The timeout is in milliseconds |
| `is_only` | Whether only tests like this one are to run |

For each worker EveryTest starts your program again. `open` then also gets `env`, the environment of the tests, and `worker` with `index` and `parallel_index`. After that comes the action `run`, one at a time:

```json
{ "file": "/shop/tests/sums.cases", "tests": [{ "index": 0, "attempt": 0, "retries": 0, "timeout": 30000 }], "keep": false }
```

`index` is the place of the test in what `collect` answered, and `attempt` is how often it failed before. Run the tests in this order, and say how it goes with these events of the session, such as `{ "event": "ended", "session": 1, "data": { "index": 0, "status": "passed", "duration": 12 } }`:

| Event | Its data |
|---|---|
| `began` | `index` |
| `printed` | `text`, as a test wrote it |
| `ended` | `index`, `status` (`passed`, `failed` or `skipped`) and `duration`. It may have `errors`, `steps`, `attachments` and `page` |

- An error has a `message`, and a `file`, `line` and `column` if you know them.
- A step has a `title`, `start`, `duration`, `error` and `steps` within it. All times are milliseconds since the test began.
- An attachment has a `name`, a `contentType` and a `path`, or a `body` in base64.
- `page` is how the screen looked when the test failed, as text.

**Stop at the first test that fails**, and answer `run`. EveryTest starts a new worker for the others and for the next attempt. When all of them are over, answer as well; what you answer does not matter.

Some tools go on after a failure, in the same page and with the same variables. If `collect` answered `"goes_on": true`, run all tests, whatever fails. Then you also try again yourself: if a test fails and its `retries` is above 0, run it again at once, that many times or until it passes, each time with `began` and `ended`. EveryTest counts them, and a test that you do not try again has failed. If your program ends in the middle, the test that ran failed, and the others run in a new worker.

If `keep` is true, you may leave a test that fails where it stopped, and say `"kept": true` in its `ended`. The same command again then asks for the action `carry_on`: read the file again, go on from there, and answer with `result`, which is like `ended`, and `saved`, the milliseconds that were not run again. If you cannot, answer with `problem`, which says why. If it stopped at the same step again, also say `"stuck": true`: if files of the app have changed, its [server](/docs/carry-on/) is started again, and you are asked again.

### Before the first test and after the last

If `hello` lists `setup`, EveryTest asks for it once in a run that has tests of yours, before the first of them. It gets `env` and `files`, the files of yours that have tests in this run, and may answer with `env`: the variables to set for all workers. `teardown` comes after the last test. Both go to the program that found the tests, not to one of the workers. If one of them fails, so does the run.

### Use a browser or another plugin

Send the event `use` to ask any plugin for something, as our own tests do: `{ "id": 1, "plugin": "chromium", "method": "open", "params": {} }`. `method` is `open`, `call` or `close`; for the last two it has the `session`, and for `call` an `action`. The answer comes as the action `used` with the same `id` and a `result` or an `error`. What happens in that session comes as the action `happened`. So you need no browser of your own, and share the one that all other tests use.

## Messages of all plugins

All other messages are in the [plugin protocol](/docs/protocol/).

## What EveryTest makes sure of

- A file you claim and find no test in fails the run. So does one with more or fewer tests than you said.
- Two formats that claim the same file fail the run, with both names.
- If you write TypeScript, only EveryTest runs the tests and says whether they passed.
- If you run them, a test with an error failed, whatever its `status` is. One that you did not end failed too, and so did one that takes longer than its timeout.
- If you run them, you are the only one who saw them. If you say that a test passed and it did not, nobody can know.
