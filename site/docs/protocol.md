---
title: Plugin protocol
description: The messages between EveryTest and a plugin, one JSON object per line.
---

EveryTest starts your program once, for all tests of a run and for the runs after it. It writes requests to stdin and reads answers from stdout. What you print to stderr shows with `everytest check --no-session`, and nowhere otherwise.

## A request and its answer

```json
{ "id": 7, "method": "call", "session": 2, "action": "rows", "params": { "args": ["select 1"] } }
```

The answer has the same `id`, and either a `result` or an `error`:

```json
{ "id": 7, "result": [[1]] }
```

```json
{ "id": 7, "error": { "code": "timeout", "message": "no row matches" } }
```

Answers may come in any order.

## Methods

| Method | What to do |
|---|---|
| `hello` | Comes first, and may come again. Answer with your `name`, `version`, `"protocol": 1` and `actions` |
| `prepare` | Get ready for the sessions that are coming. `params` has how many `sessions` there will be and how many `at_once`. It may come several times. An empty answer is fine |
| `open` | Start a session and answer with a number of your choice for it. No two open sessions have the same |
| `call` | Run one action in a session |
| `close` | End a session and release what it holds |
| `shutdown` | End the program. It rarely comes: most often stdin just ends, and your program has to end then too, once it has finished the requests it has. `plugin check` gives it 10 seconds |

Sessions share nothing with each other. Each test gets its own.

An answer without anything to say is `{ "id": 7, "result": null }`. Answer methods you do not know the same way.

## What hello answers

```json
{ "id": 1, "result": { "name": "sqlite", "version": "1.0.0", "protocol": 1, "options": [], "actions": [
  { "name": "rows", "kind": "read", "description": "The rows a query finds" }
] } }
```

`kinds` says what a plugin is besides something to test, such as [`connection`](/docs/write-a-connection/) or [`report`](/docs/write-a-report/). `options` lists what can be set, each with `name` and `description`: EveryTest then refuses any other option, and names the one that was meant. `keeps` lists variables of the environment that only this plugin gets, such as the token of a [publisher](/docs/write-a-publisher/).

The [four kinds](/docs/write-a-plugin/) of action are `act`, `read`, `select` and `expect`.

## What open gets

| Field | What it is |
|---|---|
| `options` | What the test set as `<name>Options`. `null` if it set nothing |
| `directory` | The folder of the project |
| `env` | All environment variables of the test. They can hold secrets, so do not write requests to a log |
| `timeout` | How many milliseconds the test may take, or `null`. `open` may take longer while it waits for something others use, so end by this what comes after |

## What a call gets

This is what an action for tests gets in `params`. Reports, formats, secrets and all others that no test calls get the fields that their page names there instead, without `args`. Those actions need no `kind`.

| Field | What it is |
|---|---|
| `args` | What the test passed, a last `{ timeout }` included. A regular expression is `{ "regex": "…", "flags": "…" }` |
| `target` | What was selected before, each with `name` and `args` |
| `timeout` | How many milliseconds it may take, never more than the test has left. EveryTest does not stop you when it is over |
| `not` | Whether a check should not be met |

## Error codes

| Code | When |
|---|---|
| `timeout` | The condition was not met in time |
| `invalid` | The request is wrong, and trying again cannot help |
| `unsupported` | You do not have this action |
| `closed` | The session is gone |
| `internal` | Your plugin failed |

EveryTest treats any other code like `internal`. `timeout` is shown as a `TimeoutError`, the rest only with their message. Keep that to one line.

## Notes

A plugin can tell the test something between answers, such as why a step took long. It appears in the test's trace, with what the test printed:

```json
{ "event": "note", "session": 2, "data": { "text": "Waited for the disk" } }
```

EveryTest knows a session once `open` is answered, so send the note after that.

## How long it may take

| What | Time |
|---|---|
| `hello` | 10 seconds, for all but things to test |
| `open` and `call` of something to test | As long as the test has left |
| Any answer of a format or of a plugin for secrets | 60 seconds |
| `run` of a format | For each test its timeout and 5 seconds more |
| What a report still has to do after the last test | 60 seconds |

The message names the plugin that took longer.

## Versions

`protocol` is 1. It stays 1 when something is added: a field, an action, a kind, a method, an event or a code. So a plugin you write today works with later versions of EveryTest, and one that uses something new works with older ones, without the new part. This needs one thing from you: **do without what you do not know**.

- Ignore fields you do not know. `hello` says which protocol EveryTest speaks. Answer with yours, whatever that number is.
- Answer an unknown action with the code `unsupported`, and an unknown method with `null`.
- EveryTest leaves out actions of a kind it does not know, and ignores events it does not know.

The number goes up only if something old gets another meaning. A plugin with a higher number than EveryTest speaks does not start, and the message says which of the two to update.

## Say what the time went on

An answer can have `phases`, which say why an action took as long as it did. Leave them out, and the action shows its whole time as unexplained.

```json
{ "id": 7, "result": null, "phases": [
  { "kind": "find", "at": 0, "ms": 410 },
  { "kind": "covered", "at": 410, "ms": 90, "detail": "div#cookies" },
  { "kind": "input", "at": 500, "ms": 6 }
] }
```

`at` is how many milliseconds after your program read the request it began, and `ms` how long it took. Where two overlap, the one that began later counts, the shorter one if they began together, and the first of two that are the same. So you can send one phase for all of the action, and more exact ones inside of it. What no phase covers is unexplained.

| Whose time | `kind` | What went on |
|---|---|---|
| The app's | `load` | A page or a screen loads |
| | `find` | The element is not there yet |
| | `visible`, `enabled`, `still` | The element is there, and not yet visible, enabled or at rest |
| | `covered` | Something else is in front of it. `detail` says what |
| | `condition` | What the test expects is not so yet |
| | `request` | A server has not answered yet |
| | `handle` | The app reacts to input, or runs something for the test. If `detail` is `the app did not answer in time`, the action may have had no effect: the step says so in the report of a failure and in the trace |
| The test's | `sleep` | A pause of a fixed length |
| Yours | `start`, `close` | Starting something and ending it |
| | `input` | Touching, clicking, typing |
| | `evidence` | Pictures and videos |
| | `notice` | The app was ready, and you had not seen it yet, or waited longer to be sure |
| | `engine` | Anything else that you know is yours |
| Open | `limit` | A wait that ran out. `detail` says what it waited for. It is the test's if the test passed all the same; otherwise the app may be broken, and nobody owns it |

`detail` is shown and kept in files. Never put into it what a test typed, nor anything else that can be a secret.

## The view of a failed test

An action named `view` is called when a test fails, with a `timeout` of 0. Tests cannot call it. List it in `hello` with the kind `read`, and answer at once with a `title` and `lines`. [An example](/docs/write-a-plugin/) is in the guide.

## Keep passwords out of reports

Actions named `type`, `fill`, `paste` and `submit` type their first argument. Answer `{"is_secret": true}` when it went where a password goes, and EveryTest leaves it out of the title of the step, reports, traces and everything else it writes.

Say it earlier as well, as soon as you found the field, with the event `typing_into`:

```json
{"session": 1, "event": "typing_into", "data": {"text": "Ada", "is_secret": false}}
```

A step that hangs or fails after that shows an ordinary text in its report. Without the event EveryTest hides it, and says that the field was not found. `text` is all that the action was given. In Rust, call `types_into(text, is_secret)`.

If your plugin makes a password or a key itself, say so with an event before the answer that has it. EveryTest hides it from then on:

```json
{ "event": "secret", "data": "correct-horse" }
```

## Leave pictures and videos

The options `screenshot` and `video` of a test work with your plugin if you have these actions:

| Action | What to do |
|---|---|
| `screenshot` | Answer with a PNG in base64. Tests can call it too |
| `film` | Begin to record. The argument has the `width` and `height` that the test asks for, if any |
| `endFilm` | Stop. With a path in `args`, add an extension to it, write the video there and answer the whole path. Without one, forget it |

`endFilm` comes before `close`. If a run is cut short, only `close` does, so stop recording there too.
