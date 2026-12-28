# The app's time and the tool's

Every tool has to wait for the app. To compare tools, or to say where a test spends its time, split each test in two:
**app time**, which no tool can save, and **tool time**, which is the rest. Always show the total as well.

## What counts as the app's time

Something *begins* the app's work: a navigation, an input (a click, a key), or a script of the test that changes the page. The app's
time runs from there to the last change that the app then makes, until the next beginning. For a navigation it lasts at least until
the page is loaded.

- A change is one of the page's own: its content, style or layout, or a handler of the input that runs.
- Everything else is the tool's: making a context, looking for elements, waiting for the next poll after the app is done, cleaning up.
- What the app does once the page is being closed does not count, nor does what other pages do.

**Overlap.** The parts are laid on one time line and their union is taken, so time in which two things happen counts once. A tool
that works while the app works gets that for free: it is the app's time. App time and tool time add up to the total.

**Several tools.** A test's app time is measured with each tool, as the median of its rounds. The *lowest* of these is taken off
every tool's total. So if an app runs slower because of how a tool starts its browser, that is the tool's time. When there is only
one tool, its own measurement is all there is, and such a slowdown hides in the app's time.

Only tests that passed in every round with every tool count. Record with one worker.

## How it is measured

From outside, in the same way for every tool. `relay.mjs` stands in for the browser's program. It passes on what the tool and the
browser say to each other, notes when, and has the browser record what it does, on the same clock. `split.mjs` reads both.

```sh
node compat/time/relay.mjs install             # in the place of the browsers that Playwright installed; Linux
TIME_FOLDER=results/playwright-1 npx playwright test --reporter=json > results/playwright-1/report.json
TIME_FOLDER=results/everytest-1 everytest check --no-session --reporter=json > results/everytest-1/report.json
node compat/time/split.mjs results
```

Make each `TIME_FOLDER` first. After a run, wait until there is a `.done` for each `.said` in it. Recording costs time itself, so
take totals that you publish from runs without it.

On another platform the rule is the same and needs three things on one clock: when the tool did something to the app, when the app
last changed after it, and when the test began and ended. Check it there with known delays too.

## The check with known delays

`known/` is an app whose delays are known, on top of a plain page. 10 rounds of 8 tests, all passed with both tools:

| what takes time | known, ms | found with Playwright | off by | found with EveryTest | off by |
|---|---|---|---|---|---|
| the server | 200 | 201.2 | 1.2 | 194.8 | -5.2 |
| a timer after the click | 300 | 300.1 | 0.1 | 299.6 | -0.4 |
| a busy script | 150 | 150.1 | 0.1 | 147.5 | -2.5 |
| a request after the click | 250 | 252.6 | 2.6 | 249.2 | -0.8 |
| content that comes after the load | 120 | 120.0 | 0.0 | 117.7 | -2.3 |
| nothing, but the page changes all the time | 0 | 0.3 | 0.3 | -2.5 | -2.5 |
| nothing, a script of the test changes it | 0 | -0.9 | -0.9 | -1.0 | -1.0 |

The largest error is 5.2 ms. It is the error of the delay on top of the plain page; how long the plain page itself takes is not
known from elsewhere, so that part is unchecked. This recording kept every event (`TIME_ALL=1`). Without it, the relay ended
recordings too early; that is fixed, and the check has yet to be repeated that way.

Known weak spots: an app that keeps changing for its own reasons, such as a clock, is counted up to its last change before the next
beginning, so a slow tool sees more of it. Only Chromium is measured so far.
