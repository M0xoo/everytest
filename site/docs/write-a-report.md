---
title: Write a report
description: A report of your own hears what happens in a run while it goes on, and can send it anywhere.
---

> This is new and can still change.

A report is a plugin that hears what happens in a run: which tests there are, when each begins and ends, and how the run went. It can write a file, post to a chat, or fill a dashboard. It only listens: nothing it says changes whether a test passed.

## Start from one that works

```sh
everytest plugin new report tools/our-report.mjs
everytest plugin check ./tools/our-report.mjs
```

The first command writes a report in JavaScript that makes a list in Markdown. The second one checks that it does all that EveryTest needs. It tells your report about runs that never were, two of them at once, so it writes real files. Give it options as `file=somewhere.md`.

A plugin can be in any language. Name it in one of two ways:

- **By its path**, such as `./tools/our-report.mjs`. It is a program that can be started (`chmod +x`); files that end in `.mjs` or `.js` are run with Node.
- **By its name**, such as `slack`. That is a program called `everytest-slack` in a folder on your `PATH`.

## Use it

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  reporter: ['list', { plugin: './tools/our-report.mjs', file: 'results.md' }],
});
```

Everything besides `plugin` is an option of your own. If `hello` lists them, EveryTest refuses any other and names the one that was meant. An installed one also works from the command line, without options: `everytest check --reporter=list,slack`.

Call the option that says where your report goes `file` or `folder`. Then a run on [another machine](/docs/remote/) brings the report home, though Git ignores that place.

EveryTest asks once whether it may run a program that a config names, and writes its version and checksum to `everytest.lock`. Commit that file: CI only runs what is in it. The question comes in a terminal, so a person has to run `everytest check` there once before a coding agent or a script can.

## The messages

EveryTest starts your program for each run and writes one request per line to its stdin, in JSON. Answer each with one line on stdout that has the same `id`, and either a `result` or an `error`. What you write to stderr is shown.

| Request | Answer with |
|---|---|
| `hello` | `name`, `version`, `"protocol": 1`, `"kinds": ["report"]`, `options`: what can be set in the config, and `actions`: the events you want |
| `open` | A number of your choice for this run. `params` has your `options` and the `directory` of the config |
| `call` | `null`. `action` is the name of the event, and `params` has what is below |
| `close` | `null`. The run is over |

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
{ "id": 1, "result": { "name": "ours", "version": "1.0.0", "protocol": 1, "kinds": ["report"],
  "options": [{ "name": "file", "description": "Where to write it" }],
  "actions": [
  { "name": "ended", "description": "Hears how a test went" }, { "name": "finished", "description": "Hears how the run went" }
] } }
{ "id": 2, "method": "open", "params": { "directory": "/work/shop", "options": { "file": "results.md" } } }
{ "id": 2, "result": 1 }
{ "id": 3, "method": "call", "session": 1, "action": "finished", "params": { "passed": true, "duration": 5120, "problem": null } }
{ "id": 3, "result": { "lines": ["report: results.md"] } }
```

Answer an action you do not know with the code `unsupported`, any other method you do not know with `null`, and ignore fields you do not know. That is how your report goes on working with later versions. End your program when stdin ends.

## The events

You only get those that are among your `actions`. Tests never wait for you. A report that falls more than 20,000 events or 64 MB behind is ended.

| Event | When | What it has |
|---|---|---|
| `run` | First | `id`, `started` in milliseconds since 1970, `root`, and as far as they are known `project`, `branch`, `commit`, `machine`, `person`, `agent`, `ci` |
| `found` | The tests are known | `tests`, each with `id`, `project`, `file`, `line`, `titles` from the outside in, `plugins`, and `round` for the repeats of `--repeat-each` |
| `began` | A test begins, or is tried again | `test` (its id), `attempt` (0 for the first), `at` in milliseconds since the run began, `worker` |
| `step_began` | A step begins | `test`, `step` (its number), `parent`, `title`, `kind`, `start`, `file`, `line` |
| `step_ended` | A step is over | `test`, `step`, `duration`, `error` (a text, or `null` if all went well) |
| `request` | A page got an answer, or never will | `test`, `method`, `url`, `status`, `error`, `start`, `duration` |
| `seen` | A test failed | `test`, `view` with `name` (`page` or that of a plugin), `title`, `url` and `lines`: what was on the screen, as text. If the test looked for something that was not there, `missing` is true and `similar` has the elements that come close, as texts, best first |
| `ended` | A try of a test is over | `test`, `attempt`, `status`, `is_failure`, `is_aside`, `tries_again`, `duration`, `errors` with `message`, `file`, `line` and `snippet`, `page_errors` (texts), `annotations` with `type` and `description`, `attachments` |
| `printed` | Something is printed, by a test, the config or another report | `text`, `is_error`, and `test` if a test did |
| `finished` | Last | `passed`, `duration`, `problem` if the tests could not run |

- `status` is `passed`, `failed`, `timedOut`, `skipped`, or `interrupted` if the time of the whole run was up. A test marked with `test.fail()` has the status `failed` when all is well, so go by `is_failure`.
- `is_aside` is there and true if the test failed and is [set aside](/docs/failures/). The run passes all the same, so `is_failure` is false then. The reason is in `annotations`.
- A test that fails and is tried again has an `ended` for each try. `tries_again` is true for all but the last. Other tests can come in between.
- What is not known is `null`, such as the `file` and `line` of some errors. `project` is an empty text if the config names none.
- A test in `found` without any `ended` did not run.
- `attachments` are the pictures, videos, traces and other files of a test. Each has `name`, `content_type`, and either `path`, from the project as with all files here, or `body`, which is in base64. `start` says when a video begins, in milliseconds since the test did. Copy a file when you hear of it, as a later test may remove it. Passwords in pictures and in files are not replaced.
- A step without `step_ended` was still going when the test ended. Tests that run in Node tell their steps all at once, right before `ended`, and do not tell their `annotations` and `attachments` yet.
- All durations are in milliseconds. Files are relative to the project.
- What a test types into password fields, and environment variables with names such as `API_TOKEN`, are replaced by `•••` before you get them.
- A test that is [carried on with](/docs/carry-on/) is not told until it runs from the start again.

`finished` can answer with what to do once the run is over. All of it can be left out:

| Field | What it is |
|---|---|
| `lines` | What to show under the results, such as where your report is |
| `files` | The files and folders you wrote. After a run on [another machine](/docs/remote/) they are brought back |
| `open` | A page to open in the browser, if somebody sits at the terminal. Not in CI, and not for a coding agent |

## When something goes wrong

Answer with an error, and say what the user can do:

```json
{ "id": 3, "error": { "code": "invalid", "message": "there is no channel #tests. Set `channel` in the config" } }
```

If a report cannot be written, the command says why and exits with 1, even if all tests passed. The tests and their results stay as they are. After the last test you have 60 seconds.
