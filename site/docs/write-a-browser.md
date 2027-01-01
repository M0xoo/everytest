---
title: Write a browser
description: Let your tests of pages run in another browser, or stand between EveryTest and its own.
---

> This is new and can still change.

The browser behind `page` is a plugin called `chromium`. Put your own program in its place, and the tests stay as they are.

## Start from one that works

```sh
everytest plugin new browser tools/our-browser.mjs
everytest plugin check ./tools/our-browser.mjs
```

The first command writes a plugin in JavaScript that leaves the work to our browser and sees all that goes past. Change what you want, such as an address that no test may open. That is the least work by far. The rest of this page is for a browser of your own.

The second command opens a small page in it. It fills in a field, clicks, waits, takes a picture, and sees whether two tests are kept apart. It also tries what must fail, such as a click on a button that something covers. It does not try every action, so run your own tests as well.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs` or `.js`, it has to be executable. `EVERYTEST_EXECUTABLE` in its environment is the path of `everytest`, and our browser is next to it.

## Use it

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  plugins: { chromium: './tools/our-browser.mjs' },
});
```

Each run says that your program stands in for `chromium`. EveryTest asks once in a terminal whether it may run it, and writes your answer to `everytest.lock`. CI [only runs what is in that file](/docs/extend/#what-is-the-same-for-all-of-them), so commit it.

## Messages

All of the [plugin protocol](/docs/protocol/) holds here. This page has what is different for a browser.

`hello` says `"kinds": ["browser"]`, lists the options that `open` may bring, and your actions:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
```

```json
{ "id": 1, "result": { "name": "our-browser", "version": "1.0.0", "protocol": 1, "kinds": ["browser"], "options": [{ "name": "settings", "description": "What its pages see of the world" }, { "name": "isolate", "description": "Whether a test gets a context of its own" }, { "name": "downloads", "description": "The folder for downloads" }, { "name": "holds_windows", "description": "Whether new windows wait" }], "actions": [{ "name": "goto", "description": "Load an address" }, { "name": "click", "description": "Click an element" }] } }
```

`open` begins a test. Its options are in `params` itself, and not in `options`:

```json
{ "id": 5, "method": "open", "params": { "isolate": true, "settings": { "viewport": { "width": 800, "height": 600 }, "locale": "en-US" }, "downloads": "/tmp/everytest-32210-0-downloads", "holds_windows": true } }
```

```json
{ "id": 5, "result": 1 }
```

| Option | What it is |
|---|---|
| `settings` | What the pages see of the world, such as `viewport`, `locale` or `timezoneId`. [`params.rs`](https://github.com/M0xoo/everytest/blob/main/crates/web/src/params.rs) has all of them, as `Settings` |
| `isolate` | Whether the test gets a context that nothing else has used |
| `downloads` | The folder for files that the pages download |
| `holds_windows` | Whether a window that a page opens waits for `begin_page` |
| `proxy`, `launch`, `owner`, `whole` | Only there if a test needs a proxy, a browser started in its own way, the clipboard, or a browser it launched itself. Answer with the code `unsupported` if you cannot do it |

A session begins with one page, which has the number 0. `new_page` opens another one and answers with its number. All other calls say in `page` which one they mean.

## Actions

A call has its values by name, and `timeout` in milliseconds:

```json
{ "id": 6, "method": "call", "session": 1, "action": "goto", "params": { "url": "http://localhost:3000/", "page": 0, "timeout": 29944 } }
```

```json
{ "id": 6, "result": null }
```

[`read_docs`](/docs/mcp/) with the page `chromium` lists all actions. Begin with those that the check uses: `goto`, `title`, `fill`, `click`, `expect`, `evaluate` and `screenshot`.

Answer an action that you do not have with the code `unsupported`. The step that asked for it fails, or the next one if it was about an event such as `console`. Never answer as if it had worked: the test would pass without having seen anything.

### Targets

`target` says which element is meant, in steps. Each step looks inside of what the one before found:

```json
{ "id": 8, "method": "call", "session": 1, "action": "click", "params": { "target": [{ "kind": "css", "value": "form" }, { "kind": "role", "role": "button", "name": "Buy" }], "page": 0, "timeout": 29917 } }
```

| `kind` | Finds |
|---|---|
| `css`, `xpath` | `value` is the selector |
| `role` | `role`, and maybe `name`, `exact` and states such as `checked` |
| `text`, `label` | `value` is the text |
| `attribute` | `name` and `value`, as for a placeholder or a test id |
| `filter` | Keeps those with `hasText`, `has`, `visible` and so on |
| `nth` | Keeps the one at `index`, from the end if it is negative |
| `and`, `or` | Joins with `other`, which is a target too |
| `frame` | Goes on inside of the frame |

A text is a string, or `{ "regex": "sh.p", "flags": "i" }`. If an action needs one element and two fit, answer with the code `invalid`. If none fits, wait, and answer with `timeout` when the time is over.

### Checks

`expect` has the name of the matcher, and what it is compared with:

```json
{ "id": 9, "method": "call", "session": 1, "action": "expect", "params": { "matcher": "toHaveText", "not": false, "options": {}, "target": [{ "kind": "css", "value": "#total" }], "expected": "12 €", "page": 0, "timeout": 5000 } }
```

```json
{ "id": 9, "error": { "code": "timeout", "message": "\"10 €\"" } }
```

Look again and again until it holds, and then answer. With `"not": true` it has to stop holding. Otherwise answer with the code `timeout` when the time is over. The message is what you saw last, and is shown after `Received:`.

### What other actions answer

| Action | Answer |
|---|---|
| `fill`, `types_secret` | `{ "is_secret": true }` if it is a field for a password. Then what was typed is hidden in reports |
| `evaluate` | What the function returned. With `"keep": true` it stays in the page, and the answer is `{ "object": "…", "is_undefined": false, "is_element": true }` |
| `screenshot` | `{ "data": "…" }`, a PNG in base64 |
| `cookies` | A list |
| others | `null` |

## Events

Tell EveryTest whenever the address of a page changes. `page.url()` and `toHaveURL()` live from it:

```json
{ "event": "url", "session": 1, "data": { "url": "http://localhost:3000/", "page": 0 } }
```

All other events are only sent after the test asked for them. `watch` names a `topic`: `network`, `console`, `dialog`, `filechooser`, `sockets` or `lifecycle`. `hold_requests` comes with the `patterns` of `page.route()`: every request that fits has to wait until the test has said how it goes on. Without `watch`, `page.goto()` still works, and answers `null` instead of the response.
