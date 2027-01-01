---
title: Write a page for Studio
description: Add a page to EveryTest Studio, or lines and buttons to a run and a failure, such as the tickets of your team.
---

> This is not in a release yet.

[Studio](/docs/studio/) shows what your plugin says: a page of its own in the side bar, and lines next to a run or a failed test. The plugin only says what there is, and Studio draws it. So your page looks like the others, in light and in dark.

## Start from one that works

```sh
everytest plugin new studio tools/tickets.mjs
everytest plugin check ./tools/tickets.mjs file=tickets.json
```

The first command writes a plugin in JavaScript with a page of tickets, which it keeps in a JSON file, and a button that makes one for a failure. The second one checks that Studio can show all it answers.

The check presses no button by itself, as each does something real. Name those it may press: `everytest plugin check ./tools/tickets.mjs file=try.json -- make`. It then sends the same press twice, and sees that it was done once.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs`, `.js` or `.cjs`, it has to be executable.

## Use it

```ts
// everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  studio: [{ plugin: './tools/tickets.mjs', file: 'tickets.json' }],
});
```

All but `plugin` is yours, and comes to `open` as `options`. Write `{ secret: 'TICKETS_KEY' }` for a [key](/docs/secrets/), so that it is not in the file. Studio asks each person once whether to trust the plugin before it starts it.

## Messages

Each line on your program's stdin is a request with an `id`. Write one line of JSON as the answer to each to its stdout, with the same `id`. What you write to stderr is shown.

First comes `hello`. The answer says what your program is and which options it has:

```json
{ "id": 1, "result": { "name": "tickets", "version": "1.0.0", "protocol": 1, "kinds": ["studio"], "options": [{ "name": "file", "description": "The JSON file with the tickets" }], "actions": [] } }
```

Then `open` has the `options`, and if Studio knows them, the `directory` of the project on this computer, the `project` such as `github.com/acme/shop`, and the `branch`. Answer with a number of your choice, which comes back as `session`. Each project that is open in Studio is a session of its own, so keep them apart.

All the rest are calls. Answer each within 10 seconds, or Studio says that your plugin is slow.

### pages

Comes once, after `open`. Name the pages for the side bar:

```json
{ "id": 3, "result": { "pages": [{ "id": "tickets", "name": "Tickets" }] } }
```

With `"replaces": "fixes"` a page takes the place of `To fix`. `tests` and `machines` can be replaced too, and the list of runs cannot. Studio shows it below the others until the person presses `Use it for “To fix”`.

### page

The page is opened. `params` has its `page`, and `at` if a link of yours led there with one:

```json
{ "id": 4, "result": { "again": 30, "blocks": [{ "block": "sentence", "text": "1 failure has a ticket." }] } }
```

`again` makes Studio ask again after so many seconds, at least 3, while the page is open. Answer a page you do not have with the code `invalid`.

### Blocks

| `block` | What it shows |
|---|---|
| `sentence` | `text` |
| `list` | `rows`, each with `text`, and if you like `more` below it, `end` at the right, and `cells`, small marks such as the last ten results. `title` goes above the list |
| `strip` | `name`, and `cells` in the order of time, oldest first. Each cell has a `name` for those who do not see its colour |
| `lanes` | What happened at the same time, from `start` to `end`: `lanes` with a `name` and `bars`, each with a `name`, a `start` and an `end`. Times are milliseconds since 1970 |
| `picture` | `data`, a PNG or JPEG in base64 of at most 5 MB, and `name`, which says what it shows |
| `fields` | `fields`, each with a `name` and a `text` |
| `action` | A button with an `id` and a `name`. With `sure`, Studio asks that question first |

Sentences, rows, cells and bars can have a `tone`: `good`, `bad`, `doubt` or `quiet`. Rows, cells and bars can `open` something: `{ "to": "url", "url": "https://…" }`, `{ "to": "run", "run": "r_…" }` or `{ "to": "page", "page": "tickets", "at": "T-1" }`. Of links, Studio opens only `http://` and `https://`.

Texts are shown as they are, without HTML. A block or a field that Studio does not know is left out, and the rest is shown.

### about

A run or a test is open. `params` has the `run` of a server, its `project` there and its `commit`, if they are known, and `test` if it is about one. Its `status` is `passed` or `failed`:

```json
{ "id": 5, "method": "call", "session": 1, "action": "about", "params": { "run": "r_…", "test": { "file": "checkout.spec.ts", "line": 4, "titles": ["places an order"], "status": "failed", "error": "no element matches" } } }
```

Answer with `blocks`. They are shown next to the result with the name of your plugin. Answer with the code `unsupported` if you never have anything to say here, and Studio stops asking.

### act

Somebody pressed a button. `params` has its `id` as `action`, where it was as `page` or `about`, and a `press`:

```json
{ "id": 6, "result": { "said": "T-1 is made", "open": { "to": "url", "url": "https://tickets.acme.com/T-1" } } }
```

`said` is shown, and `open` is opened, if you answer with one. Each press has its own `press`. If the same one comes again, the answer got lost: do nothing a second time, and answer the same. Remember them for as long as the session is open.

### When something goes wrong

Use the code `invalid` for what the person can mend, as they read the message, `unsupported` for an action you do not know, and `internal` for the rest, such as a service that does not answer. `close` and `shutdown` come at the end, and your program has to end when its stdin does. Answer a method you do not know with `null`, as a later EveryTest may have more. All of that is in the [plugin protocol](/docs/protocol/).

## What it cannot do

A page cannot change whether a test passed. Studio draws what the run says itself, also above a page that takes the place of one of its own, and shows what you add with the name of your plugin.
