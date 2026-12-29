---
title: Studio
description: A desktop app that shows what a test does, step by step, and helps you fix it.
---

## Open it

Studio is built from this repository for now. It needs the `everytest` command.

```sh
cargo run --release --manifest-path studio/Cargo.toml -- path/to/project
```

On a Mac, `studio/bundle.sh` makes an app of it.

> Studio is tested on a Mac only, with web pages, terminals and the iPhone simulator. Android and desktop apps were not tried in it yet.

## Watch a test

Pick a test and press `⌘R`. You see its screen as it changes, its steps in plain words, and a time line with the steps, the screen and the requests. Drag the yellow line to see how it looked at any moment.

`Code` shows the same run in the test file: how long each line took, and where it stopped.

## Fix a failure

1. Studio says what the failed step looked for, and what is closest to it on the screen.
2. Press `Use “…”` to put that into the test. If you meant something else, pick it on the screen first.
3. The test carries on from the failed step, then runs once from the start.

`Copy for agent` copies the failure, the steps and what is on the screen.

## Keys

| Key | What it does |
|---|---|
| `⌘R` | Run the test, or carry on |
| `⇧⌘R` | Run all tests |
| `⌘.` | Stop |
| `⌘K` | Find a test |
| `⌘E` | Change between steps and code |
| `↑` `↓` | The test before or after |
| `←` `→` | The step before or after |
| `Enter` | Use the suggested fix |

## Show a run in your own program

```sh
everytest check --watch
```

It prints what happens as lines of JSON: which run it is, the tests, each step, pictures of the screen, requests, and what is on the screen in the end. `crates/protocol/src/event.rs` describes them.

> Of a test that still runs in Node, only its beginning, its end and what was on the screen then are told.
