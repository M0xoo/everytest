---
title: Before you decide
description: What a team asks before it relies on a tool, and what is true today.
---

## Is it ready?

Not for everybody. There is no release yet, only a [preview](/docs/#install). Options, files and the plugin protocol can still change, and the [changelog](https://github.com/M0xoo/everytest/blob/main/CHANGELOG.md) says what did.

Try it beside what you have. Your Playwright tests stay as they are, so both can run them. [What works and what does not](/docs/playwright/)

## What happens to our data?

- **It stays with you.** EveryTest has no telemetry and does not look for updates. A run calls only whom your tests call. [A test of ours](https://github.com/M0xoo/everytest/blob/main/selftest/core/connections.spec.ts) checks that on Linux, for a page, a request and a program in a terminal. What a run leaves is in `.everytest` and `test-results` of your project.
- **Only a key sends it on.** With `EVERYTEST_KEY`, or `EVERYTEST_PROJECT` in CI, a run goes to the server that you name. [What the server gets](/docs/server/#runs), and that is not your code.
- **Passwords are left out of the text,** if they are typed into password fields. Pictures and videos show what was on the screen.
- **Deleting is for good.** A run, its project or its team takes its events and pictures with it. Backups you made keep them.

## Is it safe?

- **Tests and plugins are programs.** They run with your rights, so run only those you trust. EveryTest asks in a terminal before it runs a plugin that a file of your project names, and again when it changed. In CI it runs only those in `everytest.lock`. [How that works](/docs/extend/)
- **Downloads are checked.** The installer compares each with its published checksum. On a Mac the programs are signed. On Windows they are not yet.
- **Keys end.** A key for the server opens the runs of one project, ends after 90 days or when you say, and is kept there only as a hash.
- **Found a hole?** [Tell us in private](https://github.com/M0xoo/everytest/security/advisories/new).

## What if something breaks?

- **Your server cannot be reached:** the command says so, and your tests pass or fail as they would without it.
- **The connection to [another machine](/docs/remote/) breaks:** the run goes on there. EveryTest connects again for up to ten minutes.
- **The disk of the server is almost full:** it takes no new runs, and says why. Deleting still works.
- **The server is lost:** [a backup](/docs/server/#backups) brings it back, if you made one.

## Does it fit our company?

- **Your own server:** `everytest server` is the same program, under the same license. [Set it up](/docs/server/)
- **Sign-in:** with GitHub, GitLab, Google, Microsoft, or a service of yours that speaks [OpenID Connect](/docs/server/#services-to-sign-in-with).
- **Roles:** owners, members and viewers. [What each may do](/docs/server/#teams)

## What does it cost?

EveryTest is free, under the [Apache License 2.0](https://github.com/M0xoo/everytest/blob/main/LICENSE). You pay for the computers it runs on. If your server starts machines for runs, set [limits and a budget](/docs/server/#machines-and-limits) first.

## Can we leave again?

- **Playwright tests and Maestro flows** stay files of Playwright and Maestro. Stop using EveryTest, and they run as before.
- **Tests that ask for a `terminal`, an app or a plugin** need EveryTest. Playwright has nothing for them.
- **Reports** can be written as `json`, `junit` and `blob`, in Playwright's form.
- **If the project ends,** you have the source and may change it.

## What is missing

- A list of who did what in a team.
- A way to move single projects from one server to another. A backup moves the whole server.
- A test behind a company's proxy with a certificate of its own. It may work, but nobody has tried it for us.

Something else you need to know? [Ask in an issue](https://github.com/M0xoo/everytest/issues).
