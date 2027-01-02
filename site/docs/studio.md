---
title: Studio
description: A desktop app that shows what a test does, step by step, and helps you fix it.
---

## Open it

`EVERYTEST_STUDIO=1` installs Studio together with [EveryTest](/docs/getting-started/):

```sh
curl -fsSL https://everytest.dev/install.sh | EVERYTEST_STUDIO=1 sh
```

On Windows, in PowerShell:

```powershell
$env:EVERYTEST_STUDIO = 1; irm https://everytest.dev/install.ps1 | iex
```

Then this opens the project you are in:

```sh
everytest check --ui
```

| System | What it needs | Where it is then |
|---|---|---|
| macOS | macOS 13 | `EveryTest Studio` in `Applications` of your home folder |
| Windows | Windows 10 | In the Start menu |
| Linux | glibc 2.31, as in Ubuntu 20.04, and a Vulkan driver | In the menu of your desktop |

Use the installer rather than a download from your browser. Apple has not checked the app yet, so macOS refuses one that a browser fetched, and Windows warns with SmartScreen, because the program is not signed.

To build it yourself, run `cargo run --release --manifest-path studio/Cargo.toml -- path/to/project` in the [repository](https://github.com/M0xoo/everytest).

> Studio was tried with web pages, terminals and the iPhone simulator, and mostly on a Mac. Android and desktop apps were not tried in it yet.

## Watch a test

Pick a test and press `⌘R`. You see its screen as it changes, its steps in plain words, and a time line with the steps, the screen and the requests. Drag the yellow line to see how it looked at any moment.

`Code` shows the same run in the test file: how long each line took, and where it stopped. `Output` is what the whole run printed.

A test that failed before it passed is `flaky`. One with `test.fail()` is right when it fails and wrong when it passes, as on the command line. One that is [set aside](/docs/failures/) says until when, and why.

## Record a test

Press `Record a test` and type the address of a page. Then use the page in Studio: click, type into its fields, scroll. Each thing you do is done in the real page, and becomes a line of the test once it worked. Before you click, the line it would add is shown pale.

- **Check something** (`C`): click an element and choose what has to be true of it: that it says what it says now, that it is there, or that it says something else.
- **Undo** (`⌘Z`): takes the last line away and does the others again in a new page.
- **Save the test** (`⌘S`): writes the file beside your other tests and runs it.

To record a program in a terminal, press the terminal beside the address and type the command, such as `npm start`. What you type then goes to the program, and keys such as `Escape` and `Control+c` do too. `⌘K` checks a line of the screen, or that the program ended without an error. Check what the program asks for before you answer it: then the test waits for it too.

`⌘E` hides the code, to leave the page more room. Studio records web pages in Chromium and programs in a terminal, not apps yet.

> What you type is in the test as you typed it, passwords too. Put a password into a [variable](/docs/secrets/) before you commit the test.

## Open an earlier run

The line at the bottom left, such as `11 passed, 1 failed`, opens the list of earlier runs, also those from the command line and from agents. A run opens as it was: the steps, the requests, the text of terminals, the code that ran, and the screen where a test failed. There is no picture of a test that runs in Node, or of a fixture that fails as it is torn down. Runs from Studio have the screen at every moment. So do others with `everytest check --record pictures`, which takes longer. `Back to now` leaves it, and `Run again` runs the same test as it is now.

{{shot studio-runs "The list of earlier runs in Studio: one that failed just now, and two that passed"}}

Runs are kept in `.everytest/runs` of the project, which git ignores. All together they take up to 256 MB, then the oldest go. `everytest check --record false` keeps nothing, which is the default when `CI` is set and neither `EVERYTEST_KEY` nor `EVERYTEST_PROJECT` is. If EveryTest itself is killed, the last few milliseconds can be missing.

> What a test types into password fields or expects there, and what an address says after names such as `?token=`, is left out of the steps, messages and addresses. The code is kept as it is, so read secrets from the environment instead of writing them into a test.

## See the runs of your team

After `everytest login`, `Team` shows the runs on your [server](/docs/server/): those that go on now, and those that are over. Choose one, and Studio says what went wrong in it, with the screen where the test failed. `Open run` opens it as it was, without the code, as the server is not sent any.

`To fix` lists what the newest run of each branch failed for, one line for each reason. At the left and at the top you limit the runs to a project, a branch, a result, or to people, agents or CI.

`Tests` shows how each test of a project went in its last runs, 50 at most: a mark for each run, and how long it takes. Choose a test, and Studio says since which run it fails, why, and what each run made of it. Press a run to open the test there.

At the left you see only the tests that fail now, that pass on a second try, that take longer than they did, or that are set aside. A test got slower if its last 5 passed runs took at least half as long again as those before, and 0.2 seconds more.

If the project is open on this computer, `Set it aside` lets a test fail without failing the run: say why, and until which day. Studio writes it into [`everytest.aside.json`](/docs/failures/#set-a-flaky-test-aside), for you to commit. `Take it back` removes it.

## Pages of plugins

A project can add pages, such as the tickets of your team: they are below `Tests`, and what they say about a failure is below it, with the name of the plugin. Before a plugin runs for the first time, and after it changed, Studio asks you. `Do not run it any more` on its page takes your yes back, and it ends. [Write your own](/docs/write-a-studio-page/) in a few lines.

A page may offer to take the place of `To fix` or `Tests`. It does so when you press `Use it for “To fix”`. Studio's own count stays above it, and `Show them` opens Studio's own page.

## Fix a failure

1. Studio says what the failed step looked for, and what is closest to it on the screen.
2. Press `Use “…”` to put that into the test. If you meant something else, pick it on the screen first.
3. The test carries on from the failed step, then runs once from the start.

{{shot studio-stopped "A failed step in Studio: no button is called “Place order”, the closest is “Place your order”, with a button to use that name"}}

`Copy for agent` copies the failure, the steps and what is on the screen.

## Keys

On Windows and Linux, `⌘` is `Ctrl`, here and above.

| Key | What it does |
|---|---|
| `⌘R` | Run the test, or carry on |
| `⇧⌘R` | Run all tests |
| `⌘.` | Stop |
| `⌘K` | Find a test |
| `⌘E` | Change between steps and code |
| `↑` `↓` | The test before or after |
| `←` `→` | The step before or after |
| `Enter` | Use the suggested fix |

## Show a run in your own program

```sh
everytest check --watch
```

It prints what happens as lines of JSON: which run it is, the tests, each step, pictures of the screen, requests, and what is on the screen in the end. `crates/protocol/src/event.rs` describes them.

> Of a test that still runs in Node, only its beginning, its end and what was on the screen then are told.
