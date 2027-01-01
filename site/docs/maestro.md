---
title: Maestro flows
description: Which command to change, what runs, and what does not yet.
---

## Change one command

Where you ran `maestro test`, run this:

```sh
everytest check flows
```

| Before | Now |
|---|---|
| `maestro test flows` | `everytest check flows` |
| `maestro test -e USER=ada --include-tags smoke flows` | `everytest check -e USER=ada --include-tags smoke flows` |
| `maestro --device emulator-5554 test flows` | `everytest check --device emulator-5554 flows` |

You need no Java, and no app of ours is installed on the phone. Flows share one phone, so they run one after another.

## What runs unchanged

The flows, and the `config.yaml` that names and orders them. A flow for a phone:

```yaml flows/order.yaml
appId: org.example.shop
tags:
  - smoke
---
- launchApp
- tapOn: "Place order"
- assertVisible: "Order placed"
```

A flow with a `url` runs in Chromium:

```yaml flows/cart.yaml
url: http://localhost:3000/cart
---
- launchApp
- tapOn: "Place order"
- assertVisible: "Order placed"
```

- **Structure:** `runFlow`, `repeat`, `retry`, conditions, hooks, tags and variables. `MAESTRO_` variables of the environment are there too.
- **JavaScript:** `evalScript` and `runScript`, with `http`, `output` and `faker`.
- **Mistakes:** a command or a field that Maestro does not have is an error with its line, before anything runs.

## What we compared

| What | Same result | Same effect |
|---|---|---|
| 21 flows of our own, on the web | 20 of 21 | 14 of 21 end the same, 7 only look and change nothing |
| 8 of Maestro's own web flows | 8 of 8 | 7 of 8 end the same, 1 end cannot be read |
| Each command and check on the web | 39 of 39 checks, holding and failing | 30 of 30 |
| Each command and check on Android 16 | 42 of 42 checks, holding and failing | 57 of 60, the other 3 differ on purpose |

This is Maestro 2.14.0, on the web with Google Chrome 158 in [this run](https://github.com/M0xoo/everytest/actions/runs/52433677251), and on an emulator in [this run](https://github.com/M0xoo/everytest/actions/runs/52507717326), both of 29 December 2026 on Ubuntu 24.04. The second run is red because of a test of our Android plugin that comes after the comparison.

- **Same result:** the flow passes or fails in both. The one that differs is about dark mode, where Maestro fails.
- **Same effect:** what the page or the app got, such as clicks, keys and text, and how it ended.
- **Different on purpose, on Android:** `doubleTapOn` is a real double tap, while Maestro's is two single ones there. `scroll` and `swipe` right after a start move the app, while Maestro's move nothing.

30 of 166 commands and options are not compared on Android yet, such as the speed of `scrollUntilVisible` and of `travel`. On an iPhone the comparison is not finished, so there are no numbers for it here.

## What does not run yet

- **`retryTapIfNoChange` on an iPhone:** it never taps again, as with Maestro 2.14.0, which takes every screen that stands still for a changed one there.
- **Maestro's cloud:** `assertWithAI`, `assertNoDefectsWithAI` and `extractTextWithAI` are an error. EveryTest sends your screens nowhere.
- **On the web:** commands that only phones know are skipped with a warning. `startRecording` writes WebM instead of MP4.
- **`enabled` on the web:** Maestro 2.14.0 does not know whether something on a page is enabled, so `enabled: false` never finds anything there. In EveryTest it does.
- **On Android:** `clearKeychain` is only for iPhones, and the selector `css` only for web pages.
- **On an iPhone:** a flow that presses `Home` can fail in EveryTest where Maestro passes it. We are still looking for the cause, so do not rely on flows for iPhones yet.

## Go further

A flow and a test in TypeScript can do the same things. A test can also use a [web page](/docs/web/), a [terminal](/docs/terminal/) or a [database](/docs/database/) next to the phone. See [Android apps](/docs/android/) and [iPhone apps](/docs/ios/).
