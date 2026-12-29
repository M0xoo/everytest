# Changelog

What users notice, newest first, in the form of [Keep a Changelog](https://keepachangelog.com). There is no release yet.

## [Unreleased]

### Added

- Playwright test files run too. Their TypeScript is translated and runs in Rust; files that cannot be translated yet run in
  Node, and the run says why.
- Tests of web pages in Chromium, with frames, network routes, web sockets, workers, downloads, screenshots, videos and traces.
- Tests of command line programs in a terminal, full-screen ones too.
- Tests of Android apps, on emulators that EveryTest starts itself or on a phone you name.
- Tests of iPhone and iPad apps, in simulators.
- Tests of Mac apps.
- Tests of SQLite databases.
- Flows of Maestro, on Android, on the web and in iPhone simulators. Compared with Maestro 2.14.0 from outside both tools, these
  commands leave the same behind:
  - on Android 16: `addMedia`, `back`, `clearState`, `copyTextFrom`, `eraseText`, `hideKeyboard`, `inputText`, the `inputRandom`
    commands, `killApp`, `launchApp` with `arguments` and `permissions`, `longPressOn`, `openLink`, `pasteText`, `pressKey`,
    `scrollUntilVisible`, `setAirplaneMode`, `setClipboard`, `setDarkMode`, `setPermissions`, `startRecording`, `swipe` from an
    element, `takeScreenshot`, `tapOn`, `toggleAirplaneMode` and `toggleDarkMode`
  - on the web: `clearState`, `copyTextFrom`, `eraseText`, `inputText`, the `inputRandom` commands, `launchApp`, `longPressOn`,
    `pasteText`, `pressKey`, `setClipboard`, `startRecording`, `takeScreenshot` with `cropOn` and `tapOn`

  The others are not proven yet, and neither is any on an iPhone.
- `everytest check --on office` runs the tests on another machine, over SSH, a command or a plugin of your own, and goes on when
  the connection breaks. `everytest attach` picks a run up again.
- Plugins, in any language, for everything else.
- `screenshot` and `video` for terminals and for apps on Android and iOS, with the same modes as for pages.
- Failures with the closest matches, the steps so far and the page as text.
- A failed test waits where it stopped, and the next run carries on from there.
- A background session that stays ready for the next run, and `isolate: false` for tests that share a browser context.
- The command line options of `playwright test`, and the reports `list`, `line`, `dot`, `github`, `json` and `junit`.
- An MCP server and a skill for coding agents.
- A session that has nothing to do lets go of an Android phone after two seconds, so that other tools can use it. If a phone is in
  use, the error says by which run.
- An installer for macOS and Linux, and a package for npm with types for editors.
