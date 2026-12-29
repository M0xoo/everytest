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
| `claims` | Once in each run | `files`: every file in the folders with tests that git does not ignore | `files`: those that are yours |
| `translate` | Before the tests start, for each of them that changed | `file`, its `source`, and `imported` | See below |
| `modules` | Once in each run, if `hello` lists it | Nothing | The code of modules by their name |

`translate` answers with:

| Field | What it is |
|---|---|
| `code` | The test file, in TypeScript |
| `lines` | For each line of `code`, the line of your file it stands for. The first line is 1 |
| `tests` | How many tests `code` declares |
| `errors` | What is wrong with the file, each with `message`, `line` and `column`. Nothing runs then |
| `imports` | Files in your format that `code` imports. Each is translated as well, with `"imported": true`, and needs no test |
| `read` | Other files you read for this. The answer is kept until the file or one of these changes |

`code` can import `everytest` and files by their path, seen from your file. It can also import `format:steps` if `modules` answers `{ "steps": "export …" }`: a place for what all your tests share.

All other messages are in the [plugin protocol](/docs/protocol/).

## What EveryTest makes sure of

- A file you claim and find no test in fails the run. So does one with more or fewer tests than you said.
- Two formats that claim the same file fail the run, with both names.
- Only EveryTest runs the tests and says whether they passed.
