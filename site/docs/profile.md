---
title: Profile a run
description: What every action took, why, and what held up the run.
---

After any run, ask what its time went on. Nothing runs again for it:

```sh
everytest profile
```

It says

- whose time it was: the app's, which was not ready; the tests', such as fixed pauses; or EveryTest's. What nothing explains has a line of its own
- the slowest tests and actions, with the line and the reason
- which fixtures and hooks many tests set up again
- how busy the workers were, and which test held up the end

`--json` has all of it for programs.

## Why an action took long

Every moment of a test belongs to one phase:

| Phase | What went on |
|---|---|
| `load` | A page or a screen loads |
| `find` | The element is not there yet |
| `visible`, `enabled`, `still` | The element is there, and not yet visible, enabled or at rest |
| `covered` | Something is in front of it, and the profile says what |
| `condition` | What a check expects is not so yet |
| `request` | A server has not answered yet |
| `handle` | The app reacts to input, or a command runs |
| `sleep` | A pause of a fixed length |
| `code` | The test's own code |
| `limit` | A wait that ran out. It is the test's time if the test passed all the same. Otherwise it counts as unexplained, as the app may be broken |
| `start`, `close` | Browsers, apps, devices and plugins start and end |
| `input` | Clicking, touching, typing |
| `evidence` | Pictures, videos and traces |
| `notice` | The app was ready, and EveryTest had not seen it yet, or waited a moment longer to be sure: for a drawing, for fonts, or after a page has loaded |
| `engine` | EveryTest's own work |

Test files that need Node do not say this yet: their time is unexplained.

## Compare two runs

Keep a copy of `.everytest/last-run.json`, change something, and run again:

```sh
cp .everytest/last-run.json before.json
everytest check
everytest profile --compare before.json
```

It says which tests became slower or faster, and what they spend the difference on. To look at a run of your CI, keep that file there and name it: `everytest profile that-run.json`.

## See it as a time line

```sh
everytest profile --trace trace.json
```

Open the file in [Perfetto](https://ui.perfetto.dev). Each worker has its tests and steps, and below them why they took that long.
