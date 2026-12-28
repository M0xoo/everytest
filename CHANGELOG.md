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
- Tests of SQLite, Postgres, MySQL and MariaDB databases. Every test gets a database of its own, on a server that EveryTest starts or one you name.
- Tests of what an app keeps in Redis or Valkey, with an empty database for every test.
- Tests of what an app keeps in MongoDB, with a database for every test.
- Tests of what an app sends through RabbitMQ, with a virtual host for every test.
- Tests of what an app sends through Kafka, with a broker without topics for every test.
- Tests of the mails an app sends, with a mail server for every test that delivers nothing.
- Tests of the files an app keeps in S3 or a server that speaks like it, with a bucket for every test.
- Maestro's flows run as they are, on Android.
- Plugins, in any language, for everything else.
- `screenshot` and `video` for terminals and for apps on Android and iOS, with the same modes as for pages.
- Failures with the closest matches, the steps so far and the page as text.
- A failed test waits where it stopped, and the next run carries on from there.
- A background session that makes the next run start faster, and `isolate: false` for tests that share a browser context.
- The command line options of `playwright test`, and the reports `list`, `line`, `dot`, `github`, `json` and `junit`.
- An MCP server and a skill for coding agents.
- An installer for macOS and Linux, and a package for npm with types for editors.
