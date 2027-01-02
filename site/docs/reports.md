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
| `github` | The list, and failures as notes on the changed lines of a pull request, and both on the page of the job |
| `json` | Everything, for other programs |
| `junit` | XML that most CI systems read |
| `blob` | A file that `playwright merge-reports` reads, to join the parts of a sharded run |
| `html` | A page with the pictures, videos and traces of every test |
| `null` | Nothing |

`json` and `junit` print to the terminal, unless the config names an `outputFile`.

Reporters from packages and your own ones get the run once it is over, from the `playwright merge-reports` of your project, which starts Node once. They cannot show progress while tests run.

## Look at a run in the browser

```sh
everytest check --reporter=html
```

The page is `playwright-report/index.html`, next to the config. Open the file; it needs no server. For every test it shows what went wrong, the steps, and what [`screenshot`, `video` and `trace`](/docs/web/) left behind. Click a step to see that moment in the video of a page or a phone.

The pictures and videos are copied to `data` beside the page, so keep the whole folder to look at it later. The next run writes over it.

As in Playwright, the page opens by itself when a test fails and you are at the terminal, but not in CI. The command ends all the same, as nothing has to serve the page. These options work as they do there:

| In the config | In the environment | What it does |
|---|---|---|
| `outputFolder` | `PLAYWRIGHT_HTML_OUTPUT_DIR` | Another folder |
| `open` | `PLAYWRIGHT_HTML_OPEN` | `always`, `never` or `on-failure` |
| `title` | `PLAYWRIGHT_HTML_TITLE` | A title for the page |
| `attachmentsBaseURL` | `PLAYWRIGHT_HTML_ATTACHMENTS_BASE_URL` | Where the page looks for pictures, videos and other files, if you upload `data` elsewhere. Ends with `/` |

To look at the page of the last run again, or at one in another folder:

```sh
everytest show-report
everytest show-report downloads/playwright-report
```

## In a config

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  reporter: [['list'], ['junit', { outputFile: 'results.xml' }]],
});
```

The files are written in the form of Playwright's `json` and `junit` reports.

## A report of your own

A report can be a program in any language, which hears what happens while the tests run:

```sh
everytest plugin new report tools/our-report.mjs
```

[Write a report](/docs/write-a-report/) has all of it.

> Tests that still run in Node leave out their annotations and ids.
