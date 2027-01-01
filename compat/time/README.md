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

## What the test waits for itself

A `waitForTimeout`, or a `sleep` made of `setTimeout`, is no tool's time and not the app's: it is a third part, "the test's own
waits", shown beside the other two. It counts from the call until it is over, except while the tool does something to the page or
where two of them overlap. As with app time, the lowest measurement of a test is taken off every tool's total.

`waits.mjs` marks these calls in the test files, in a copy of the project and once for all tools. Each then prints when it began
and ended, and `split.mjs` finds that in the tools' JSON reports. The lines of the tests stay where they are.

## How it is measured

From outside, in the same way for every tool. `relay.mjs` stands in for the browser's program. It passes on what the tool and the
browser say to each other, notes when, and has the browser record what it does, on the same clock. `split.mjs` reads both.

```sh
# Changes the tests: only in a copy of the project. After the folder come files to leave alone, such as a server.
node compat/time/waits.mjs path/to/the/tests server.mjs
node compat/time/relay.mjs install             # in the place of the browsers that Playwright installed; Linux, and Windows with rustc
node compat/time/relay.mjs serve &            # Windows only: records, and has to run all the time
TIME_FOLDER=results/playwright-1 npx playwright test --reporter=json > results/playwright-1/report.json
TIME_FOLDER=results/everytest-1 everytest check --no-session --reporter=json > results/everytest-1/report.json
node compat/time/split.mjs results
```

Make each `TIME_FOLDER` first. After a run, wait until there is a `.done` for each `.said` in it. Recording costs time itself, so
take totals that you publish from runs without it.

On another platform the rule is the same and needs three things on one clock: when the tool did something to the app, when the app
last changed after it, and when the test began and ended. Check it there with known delays too.

## The check with known delays

`known/` is an app whose delays are known, on top of a plain page. 9 tests, 10 times in each of 5 recordings, all passed with both tools.
How far off each delay was found, in ms (run 53060617918):

| what takes time | known, ms | Linux, Playwright | Linux, EveryTest | Windows, Playwright | Windows, EveryTest |
|---|---|---|---|---|---|
| the server | 200 | 0.1 | -5.7 | 1.0 | 0.0 |
| a timer after the click | 300 | -0.3 | -2.0 | 12.8 | 1.7 |
| a busy script | 150 | -0.6 | -2.1 | -0.1 | 0.0 |
| a request after the click | 250 | 2.2 | -0.1 | 10.6 | 2.5 |
| content that comes after the load | 120 | 0.2 | -1.9 | 3.1 | 1.4 |
| nothing, but the page changes all the time | 0 | 25.4 | -1.8 | -0.1 | -0.1 |
| two waits that the test asks for itself | 400 | 0.1 | -228.6 | 5.0 | -229.0 |
| nothing, a script of the test changes it | 0 | -1.7 | -2.9 | -0.8 | -0.8 |

Every delay of the app is found within 6 ms on Linux and 13 ms on Windows. The page that changes all the time, every 50 ms, shows the
weak spot below: with the slower tool one more of its changes counted, in other runs on Windows too. As the lowest measurement is taken
off every tool, that did not reach the comparison.

EveryTest looks at the page while the test waits itself, to be ready for the next click, and that part of a wait does not count as the
test's own. So a suite with such waits has too little taken off both tools.

These are errors of the delay on top of the plain page; how long the plain page itself takes is not known from elsewhere, so that
part is unchecked.

Known weak spots: a timer that a test only keeps as a limit counts as a wait once it goes off, and one that comes from
`node:timers` or from a package is not seen. An app that keeps changing for its own reasons, such as a clock, is counted up to its last change before the next
beginning, so a slow tool sees more of it. Only Chromium is measured so far.
