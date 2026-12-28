---
title: Reports
description: Write results for people, for GitHub, or for other programs.
---

## Choose a report

```sh
everytest check --reporter=list,junit
```

| Name | What it writes |
|---|---|
| `list` | A line for every test |
| `line` | One line that keeps changing |
| `dot` | A dot for every test |
| `github` | Failures as notes on the changed lines of a pull request |
| `json` | Everything, for other programs |
| `junit` | XML that most CI systems read |

## In a config

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  reporter: [['list'], ['junit', { outputFile: 'results.xml' }]],
});
```

The files are the same as those Playwright writes.

> Tests that still run in Node leave out their annotations and ids.
