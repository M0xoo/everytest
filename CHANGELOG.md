# Changelog

What users notice, newest first, in the form of [Keep a Changelog](https://keepachangelog.com). There is no release yet.

## [Unreleased]

### Added

- Playwright suites run as they are. Their TypeScript is translated and runs in Rust; files that cannot be translated yet run in
  Node, and the run says why.
- Tests of web pages in Chromium, with frames, network routes, web sockets, workers, downloads, screenshots, videos and traces.
- Tests of command line programs in a terminal, full-screen ones too.
- Tests of Android apps, on emulators that EveryTest starts itself or on a phone you name.
- Tests of iPhone and iPad apps, in simulators.
- Tests of Mac apps, in the background.
- Tests of SQLite databases.
- Maestro's flows run as they are, on Android.
- `everytest check --on office` runs the tests on another machine, over SSH, a command or a plugin of your own, and goes on when
  the connection breaks. `everytest attach` picks a run up again.
- `everytest server` runs a server for a team, and `everytest login` signs in to it with GitHub, GitLab, Google, Microsoft or a
  service of your own. With a key, `everytest check` sends its run there while it goes on;
  jobs of GitHub Actions and GitLab need none.
- Plugins, in any language, for everything else.
- `screenshot` and `video` for terminals and for apps on Android and iOS, with the same modes as for pages.
- Failures with the closest matches, the steps so far and the page as text.
- A failed test waits where it stopped, and the next run carries on from there.
- A background session that makes the next run start faster, and `isolate: false` for tests that share a browser context.
- Passwords stay out of steps, reports, traces and what `--watch` and the MCP server tell: what a test types into a password field,
  and environment variables with names such as `SHOP_PASSWORD` or `API_TOKEN`.
- The command line options of `playwright test`, and the reports `list`, `line`, `dot`, `github`, `json` and `junit`.
- An MCP server and a skill for coding agents.
- Studio, a desktop app that shows a run step by step and helps to fix a failed test, and `--watch`, which tells other programs
  what happens in a run.
- An installer for macOS and Linux, and a package for npm with types for editors.
