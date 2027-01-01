# Security

Please report a security problem in private, not in an issue:
[open a report](https://github.com/M0xoo/everytest/security/advisories/new). Say which commit you used, what happens, and how to
repeat it. You get an answer there, and credit in the advisory if you want it.

Fixes go to `main`. There are no releases yet, so no older versions are supported.

## What counts

Tests, configs and plugins are programs, and EveryTest runs them with your rights: only run those you trust. That they can read files
or start programs is not a problem of EveryTest.

These are:

- A web page or an app under test that reaches files or programs of the computer that runs the test.
- Another user of the computer who can use or read a background session.
- Passwords or tokens that end up in reports, traces or logs although the docs say that they are left out.
