# How fast EveryTest is

[`board.json`](board.json) has every comparison with another tool, also those we lose. `node bench/board.mjs` prints it as a table,
and the Compare page of the site reads it.

| File | What it does |
|---|---|
| `measure.mjs` | Times one suite in EveryTest and its rivals, by turns |
| `board.mjs` | Prints the board, and takes new results over: `node bench/board.mjs add results/*.json` |
| `gate.mjs` | Compares two builds of EveryTest and fails when the second is clearly slower |
| `suites/` | The suites, each written in every tool the way its own users would write it |

[Speed board](../.github/workflows/speed.yml) measures every Monday and by hand. [Speed](../.github/workflows/speed-gate.yml) runs the gate
for pull requests.

## When a comparison counts

- Every test has the same result in both tools, in every round. If not, the row says "does not count".
- Every test did the same to the app, seen from outside both tools: what its server got, what it stored, what is in its files. Two tools
  can both say "passed" when one of them did only half of it. A row that nobody checked says "effect not checked" and is no win. If the
  effects differ, the row has no times.
- The tools take turns on one machine, at least five rounds, or three for a whole project, which takes long. The table has the median, the fastest and the slowest.
- It is "faster" or a "LOSS" only when neither median is among the rounds of the other tool. Otherwise it is "about the same", which fails the bar.
- The other tool runs in the fastest way that its users would use, and `how` says which.
- In every round one test is broken on purpose. Both tools have to notice.
- The time is that of the whole run, from starting the tool to its end. A row that leaves something out says so in `scope`.

The bar is met when EveryTest is faster and its own time is at most half. The time of the app is not part of it, nor are the waits that the
tests themselves ask for, such as `waitForTimeout`: a row has them as `app` and `own`.

The app's time is measured in a run of its own, `appRun`, with one test at a time: recording it takes time too. Tests that run at once have none,
as their app times overlap. A wait for a change of colour is the app's time. On Android it is how long the system says that the app's screens
took to open, read after each run; the shorter one of the two tools counts.

## The kinds of run

| Run | EveryTest | Others |
|---|---|---|
| First | Nothing is ready, as in CI (`--no-session`) | As they always start |
| Later | Its session is ready | As they always start, unless they can keep something ready too |
| After a repair | One test failed, was repaired, and runs again | The same test alone |

## Long and short

A long suite (`node bench/measure.mjs web-long …`) has about 200 tests: the files of the short one many times, as a project has many files. It says
how fast tests run, and is the one to quote. The short ones have about ten tests, and say what a start and one small change take: there most
of the time is that of starting Node.

## A suite

`suites/<name>/suite.mjs` says which tests there are, by title, and how each tool runs them. Every tool has a folder with its own tests and
the exact versions in its `package.json`. All of them write a JUnit report, and `prepare.mjs` compares those.

`isHeldByOne` says that only one tool at a time can hold what is tested, as with an Android phone (`free` takes it from a tool that was stopped): each tool then gets it free, and a warm
one runs once uncounted before it is measured.

On the web both tools have to start the same browser: another one, or another version, makes a row that does not count. `isBrowserSeen` has the
server look up, in runs that do not count for time, which program opened its page. Cypress cannot drive the headless shell of `web`, so
`web-chrome` runs the same tests with a whole Chrome in both.

`android-appium` runs the same tests, written for Appium, against its server and against `everytest appium`; `android-appium-usual` does so with
Appium's usual settings, where it waits until the app is idle.

Web suites also run EveryTest with `--isolate false`: all tests of a worker share one browser context, as tests of tools without contexts do. The
table shows it as "shared browser" beside the default, never instead of it, and a row has it as `shared`. It counts only if every test ends
as in the other tool in all rounds, and in three more runs in a random order (`--shuffle`) that are not timed. If not, the table names the tests that need a clean browser and shows no time.

On a phone a long suite takes minutes a run, so it is only measured from the start, without a session.

An app that keeps something between runs has a `reset`, which is called before each.

`effect` in `suite.mjs` reads what a run did, from the folder `$EFFECTS`. The app or its server writes there, never a tool or a test. Where
the system knows it instead, `look` fetches it after the run: Android's own log says which screens opened. The iPhone app writes to a file of the
Mac, which an app in a simulator can.

```sh
cargo build --release
node bench/measure.mjs terminal target/release/everytest --rounds 7
node bench/board.mjs show results/terminal.json
```
