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
| `github` | The list, and failures as notes on the changed lines of a pull request |
| `json` | Everything, for other programs |
| `junit` | XML that most CI systems read |
| `blob` | A file that `playwright merge-reports` reads, to join the parts of a sharded run |
| `html` | Playwright's report as a web page |
| `null` | Nothing |

`json` and `junit` print to the terminal, unless the config names an `outputFile`.

`html`, reporters from packages and your own ones get the run once it is over, from the `playwright merge-reports` of your project, which starts Node once. They cannot show progress while tests run.

## In a config

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  reporter: [['list'], ['junit', { outputFile: 'results.xml' }]],
});
```

The files are written in the form of Playwright's `json` and `junit` reports.

> Tests that still run in Node leave out their annotations and ids.
