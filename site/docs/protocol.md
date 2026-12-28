---
title: Plugin protocol
description: The messages between EveryTest and a plugin, one JSON object per line.
---

EveryTest starts your program once. It writes requests to stdin and reads answers from stdout.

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
| `hello` | Answer with your name, version, `"protocol": 1` and your actions |
| `prepare` | Get ready for the sessions that are coming. You may answer at once |
| `open` | Start a session and answer with a number for it. `params.options` has the options of the test |
| `call` | Run one action in a session |
| `close` | End a session and release what it holds |
| `shutdown` | End the program |

Sessions share nothing with each other. Each test gets its own.

## What a call gets

| Field | What it is |
|---|---|
| `args` | What the test passed. A regular expression is `{ "regex": "…", "flags": "…" }` |
| `target` | What was selected before, each with `name` and `args` |
| `timeout` | How many milliseconds it may take |
| `not` | Whether a check should not be met |

## Error codes

| Code | When |
|---|---|
| `timeout` | The condition was not met in time |
| `invalid` | The request is wrong, and trying again cannot help |
| `unsupported` | You do not have this action |
| `closed` | The session is gone |
| `internal` | Your plugin failed |

## Show what there was to see

If you have an action named `view`, it is called when a test fails. Answer with a `title` and `lines`, and they become part of the report:

```json
{ "title": "shop.db", "lines": ["orders: 1 row", "carts: 0 rows"] }
```

## Leave pictures and videos

The options `screenshot` and `video` of a test work with your plugin if you have these actions:

| Action | What to do |
|---|---|
| `screenshot` | Answer with a PNG in base64. Tests can call it too |
| `film` | Begin to record. The argument has the `width` and `height` that the test asks for, if any |
| `endFilm` | Stop. With a path in `args`, add an extension to it, write the video there and answer the whole path. Without one, forget it |

`endFilm` comes before `close`. If a run is cut short, only `close` does, so stop recording there too.
