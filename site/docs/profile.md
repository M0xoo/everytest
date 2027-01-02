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
- how busy the workers were, and which test or file held up the end
- how long the tries took that failed and were run again
- what would make the run faster

`--json` has all of it for programs.

## What it finds

Each finding says what the run has shown, where, what to change, and about how much shorter the run would be. With several workers, only what the busiest one saves makes the run shorter. These times are estimates: "up to" means that it may also be less.

| Finding | When |
|---|---|
| `fixed-pause` | A pause went on after the page had stopped changing, or the step after it had nothing to wait for |
| `same-sign-in` | Three or more tests sign in with the same steps, and one of these names a password |
| `slow-set-up` | Three or more tests set up the same slow fixture, and no page is a part of it |
| `few-workers` | The workers were always busy, and there are processors to spare |
| `wait-runs-out` | A wait ran into its limit every time, and the tests passed |
| `slow-request` | Three or more tests wait for the same slow answer |
| `last-test` | One test, or the tests of one file, still ran when the other workers were done |

What would save less than 0.2 s or 2 % of the run is left out. Only tests that passed count. A pause before a check that something does *not* appear is left alone, as that check may need it.

## Why an action took long

Every moment of a test belongs to one phase:

| Phase | What went on |
|---|---|
| `load` | A page or a screen loads |
| `find` | The element is not there yet |
| `visible`, `enabled`, `still` | The element is there, and not yet visible, enabled or at rest |
| `covered` | Something is in front of it, and the profile says what |
| `condition` | What a check expects is not so yet |
| `request` | A server has not answered yet. If the page never reads the answer, this is `condition` |
| `handle` | The app reacts to input, or a command given to `exec` runs. What a check waits for in a terminal is `condition` |
| `sleep` | A pause of a fixed length |
| `code` | The test's own code |
| `limit` | A wait that ran out. It is the test's time if the test passed all the same. Otherwise it counts as unexplained, as the app may be broken |
| `start`, `close` | Browsers, apps, devices and plugins start and end |
| `input` | Clicking, touching, typing |
| `evidence` | Pictures, videos and traces |
| `notice` | The app was ready, and EveryTest had not seen it yet, or waited a moment longer to be sure: up to one drawn frame before an action, for fonts, or after a page has loaded |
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
