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

### Let your agent look at the screen

`assertWithAI`, `assertNoDefectsWithAI` and `extractTextWithAI` need somebody who looks at a picture. Maestro has a paid service for it. In EveryTest it is the agent you name, in the same way as for [`everytest fix`](/docs/fix/):

```sh
everytest check flow.yaml --agent command --option run='claude -p --allowedTools Read'
```

For each of these commands the agent is started once, in a folder that has only the picture `screen.png`. That costs what your agent costs, and the picture, with all that is on the screen, goes to whoever runs your agent's model. Without `--agent` no picture goes anywhere.

- **They are optional, as in Maestro:** if the agent finds a fault, gives no answer that can be read within 5 minutes or is not there, the flow goes on, and the run prints why. With `optional: false` the flow fails.
- **An answer can be wrong:** it is what a model thinks of a picture, and words in the picture can mislead it.
- **The agent is not locked in:** it may do all that its command may.

## What we compared

| What | Same result | Same effect |
|---|---|---|
| 21 flows of our own, on the web | 20 of 21 | 14 of 21 end the same, 7 only look and change nothing |
| 8 of Maestro's own web flows | 8 of 8 | 7 of 8 end the same, 1 end cannot be read |
| Each command and check on the web | 39 of 39 checks, holding and failing | 30 of 30 |
| Each command and check on Android 16 | 42 of 42 checks, holding and failing | 57 of 60, the other 3 differ on purpose |
| 20 flows of our own and 2 of Maestro's, on an iPhone simulator | 19 of 22 | 19 of 22 leave the phone the same |

This is Maestro 2.14.0, on the web with Google Chrome 158 in [this run](https://github.com/M0xoo/everytest/actions/runs/52433677251), and on an emulator in [this run](https://github.com/M0xoo/everytest/actions/runs/52507717326), both of 29 December 2026 on Ubuntu 24.04. The second run is red because of a test of our Android plugin that comes after the comparison. The iPhone is a 17 Pro in the simulator of Xcode 26.6, on macOS 26: [the results](https://github.com/M0xoo/everytest/actions/runs/53037815681) of 31 December 2026 and [how the phone was left](https://github.com/M0xoo/everytest/actions/runs/53095495734) of 1 January 2027.

- **Same result:** the flow passes or fails in both. The one that differs on the web is about dark mode, where Maestro fails.
- **Same effect:** what the page or the app got, such as clicks, keys and text, and how it ended.
- **Different on purpose, on Android:** `doubleTapOn` is a real double tap, while Maestro's is two single ones there. `scroll` and `swipe` right after a start move the app, while Maestro's move nothing.
- **Different on an iPhone:** three flows that open Settings fail in Maestro, always or in some rounds. Settings adds a row while it opens, and Maestro taps where the row it looked for was before. EveryTest passes them in all 10 rounds.
- **How the phone was left:** the picture on the screen, light or dark, the photos and the running apps. Three flows differ here, and not the same three: one could not be compared, as Maestro fails it. One types a random number. The third has the icon of Maestro's helper app on the home screen.

30 of 166 commands and options are not compared on Android yet, such as the speed of `scrollUntilVisible` and of `travel`. On an iPhone, 135 of the 166 have the same effect, 2 differ on purpose, 8 do not exist there and 21 are not compared yet. [A script](https://github.com/M0xoo/everytest/blob/main/compat/maestro/covered.py) counts that from the results of our runs, here those up to 1 January 2027.

### How long it takes on an iPhone

| Flows | Maestro 2.14.0 | EveryTest |
|---|---|---|
| Maestro's 2 flows for the Wikipedia app | 183.6 s | 56.8 s |
| The same, with a start for each | 219.5 s | 59.7 s |
| 17 flows of our own | 358.8 s | 202.8 s |

This is the median of 10 rounds on the simulator above, on a machine of GitHub with 3 processors, for all of the time, the app's own too. The 17 are those that end the same in both, so the three from above are not among them. Two of the 17 take as long in EveryTest as in Maestro: one starts and stops apps, and one changes settings of the phone.

## What does not run yet

- **`retryTapIfNoChange` on an iPhone:** it never taps again, as with Maestro 2.14.0, which takes every screen that stands still for a changed one there.
- **Maestro's cloud:** EveryTest never uses it. `assertWithAI`, `assertNoDefectsWithAI` and `extractTextWithAI` ask [your own agent](#let-your-agent-look-at-the-screen) instead.
- **On the web:** commands that only phones know are skipped with a warning. `startRecording` writes WebM instead of MP4.
- **`enabled` on the web:** Maestro 2.14.0 does not know whether something on a page is enabled, so `enabled: false` never finds anything there. In EveryTest it does.
- **On Android:** `clearKeychain` is only for iPhones, and the selector `css` only for web pages.

## Go further

A flow and a test in TypeScript can do the same things. A test can also use a [web page](/docs/web/), a [terminal](/docs/terminal/) or a [database](/docs/database/) next to the phone. See [Android apps](/docs/android/) and [iPhone apps](/docs/ios/).
