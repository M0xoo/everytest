---
title: Another machine
description: Run tests on a machine you have, with the output, results and reports of a local run.
---

> This is new and can still change.

Name the machine in `machines.yml`, next to your project:

```yaml machines.yml
office:
  machines:
    linux: { ssh: build-box }
```

Then run your tests there:

```sh
everytest check --on office
```

All of EveryTest runs on that machine, with its browsers, terminals and servers. You see the same output, get the same exit code, and find reports, traces and pictures in the same folders as after a local run.

Without a file, give an address: `everytest check --on ssh://me@build-box:2222`.

`linux`, `mac` and `windows` say what the machine is. In a group with several of them, tests go to `linux`; give a Mac a group of its own. You can leave `machines` out if the `connection` says enough.

## What the machine needs

- An SSH key that lets you in. EveryTest asks for no passwords: `ssh build-box` has to work without a question. Run it once first, so that your computer knows the machine, and unlock a key that has a passphrase with `ssh-add`.
- What your tests need: a browser, and Node if they import packages or Node's own modules, like `node:fs`. The login shell there has to find `node`.
- The packages of your project, if it has any. `node_modules` is not sent, as packages of one system may not run on another. The first run says in which folder to install them, such as `~/everytest/3f2a…/shop`. Install them again when the lock file has changed: EveryTest does not do it, and tests would run with the old ones.

EveryTest copies itself over the first time, and again when you have another version. Versions do not get in each other's way.

See whether a machine is ready, before you run anything there:

```sh
everytest machine office
```

It says how fast each machine of the group answers, its system, its versions of EveryTest and Node, how much of its disk is free, and which runs go on there now. It sees only runs of the account you connect with. Like a first run, it sets up EveryTest there if this version is missing. It fails if one of the machines cannot be reached, so a script can ask it too.

EveryTest runs your own `ssh`. To log in only once for several commands, turn on `ControlMaster` in your SSH config.

A run warns you as well when less than 1 GB is free there.

### A machine with another system

From a Mac to a Linux machine, say, EveryTest needs its programs for that system. It downloads them once from the release of its own version, says so, and keeps them in `~/.cache/everytest/programs`.

| Variable | |
|---|---|
| `EVERYTEST_DOWNLOADS` | Where the releases are instead: the address of your own copy, or a folder. In it, the files are in `download/v0.1.0/` |
| `EVERYTEST_NO_DOWNLOADS=1` | Download nothing. The message then names the file you need and the folder for its programs |

On Windows, the download goes through the shell that comes with Git for Windows. Without Git, EveryTest stops and names the file and the folder.

The download has to match `SHA256SUMS` of the release, or nothing runs. That proves that it arrived whole. It does not prove who built it, as both come from the same place. Releases also carry a signed statement of that, which EveryTest does not check. You can, with GitHub's own tool, and then put the programs into place by hand:

```sh
gh attestation verify everytest-linux-arm64.tar.gz --repo M0xoo/everytest
```

A build of your own has no release. Build the same source for the other system too, and put the programs into a folder next to `everytest` that is called, for example, `linux-arm64`.

## What travels

| | |
|---|---|
| Files of the project | Those that are new or changed since the last run. What you delete goes there too |
| What Git ignores | Stays on your computer, `node_modules` included |
| Files that look like secrets and are not in Git: `.env` and others that begin with `.env.`, `.envrc`, `.npmrc`, `.netrc`, SSH keys, and those that end in `.pem`, `.key`, `.crt`, `.cer`, `.p12`, `.pfx`, `.jks` or `.keystore` | Stay on your computer |
| Environment variables | Stay on your computer, except `CI`, `TZ`, `NO_COLOR`, `FORCE_COLOR`, `EVERYTEST_RUNTIME`, and those of Playwright that say where `json` and `junit` go |

The output names the files that look like secrets and were not sent. If a test fails and asked for something that Git ignores, the end of the output says so. A test file that Git ignores and your config runs all the same, as with `respectGitIgnore: false`, makes the run fail and is named: send it with `git add -f`, or copy it to the machine once.

EveryTest knows secrets only by these names. **Every other file that Git does not ignore is sent**, such as `service-account.json`: put it in `.gitignore` to keep it here. In a folder without Git, everything goes except `node_modules` and files with these names.

What tests need of all this has to be on the machine: put a file such as `.env` into the folder of the project there, where it stays, and set a variable in the profile of the login shell, such as `~/.profile`.

Files live in `~/everytest` on the machine. Install packages there once: they are kept between runs. In CI, all jobs of a repository share one folder there, and wait for each other. A project that has not run there for 30 days is removed. EveryTest stays ready there for the next run and ends by itself after 15 minutes. `everytest stop` ends only what runs on your own computer.

Other accounts on the machine cannot read `~/everytest`. Everybody who uses the same account can.

Reports, traces, pictures and new snapshots come back. Reports have the paths of your computer, traces those of the machine. A file that you changed in the meantime is not overwritten. The output names the files of your project that tests changed.

Your own config says which folders are for results, and not the machine: anything else that Git ignores here stays as it is, and so do Git's own files and everything outside of the project.

## When the connection breaks

The run goes on. EveryTest connects again, for up to 10 minutes, and shows the output from where it stopped. If you closed the laptop or the terminal:

```sh
everytest attach
```

It shows the last run in this folder from its beginning, goes on with it if it is not over, and fetches its reports.

It works in the folder, and on the computer, where you started the run. `Ctrl-C` stops the run on the machine too.

## Join a run from another computer

`everytest machine office` shows the address of each run that goes on there. Give it to `attach`, in your copy of the project:

```sh
everytest attach --on office 3f9c21d07b5e-8a41c6e2f07d93b5
```

It shows the run from its beginning, goes on with it, and fetches its reports, traces and pictures. Files of the project that tests changed are only named, and stay as they are in your copy. `Ctrl-C` only stops looking: the run goes on.

This needs no more than `--on office` does: a login to the same account on the machine.

## Fix and carry on

Run a single test, and if it fails it waits where it stopped, for 15 minutes. Fix it and run the same command again, as [on your own computer](/docs/carry-on/).

## Several runs at once

A second run of the same folder waits for the first one. Runs of different folders, and of different people, go on side by side, and share the ports, databases and other programs of the machine. Two apps on port 3000 get in each other's way, and with `reuseExistingServer` **your tests may run against the app of somebody else**. Give every project its own ports, or everybody their own machine.

## Several machines

Give a list, and a run goes to the first machine that answers, busy or not. The output says which one it is:

```yaml machines.yml
office:
  machines:
    linux: [{ ssh: build-box }, { ssh: old-box }]
```

With `--machines`, the tests are shared between as many of them as you say, the first that answer:

```sh
everytest check --on office --machines 2
```

There is one output, one report and one result, as from one machine. A machine that is done early takes over tests from the others, so you do not cut the tests into parts yourself. Tests that run in order in one worker stay together. Projects that others depend on, the global setup and `webServer` run on every machine, as each has an app and data of its own.

A single test runs on one machine, the first that answers. If it fails it waits there, and the next run [carries on from it](#fix-and-carry-on). In CI, where no test waits, it starts on all of them.

If a machine is lost and does not come back within 30 seconds, the others run all its tests again, as the files that those left are lost with it. The output says how many. Such a test may have done something twice, for example in a database that all machines use.

What tests write comes back from every machine. A file that several of them changed in different ways, such as the log of your app, comes from the first one, and the output names it for the others.

## Leave the app on your computer

If only your computer can run the app, or you want to test it as it runs there, leave it where it is:

```sh
everytest check --on office --app-here
```

What [`webServer`](/docs/api/) starts then runs on your computer. Tests on the machine use the same address as always, such as `http://localhost:3000`: EveryTest opens that port there and passes on what goes through it, over the connection it has anyway. An app that runs already is used if its `webServer` has `reuseExistingServer: true`.

- **Each `webServer` needs a `url` or `port` on `localhost`.** Only these ports of your computer can be reached from there, by everyone who uses that machine, and only while the run lasts.
- **Pages load more slowly**, as everything they fetch comes from your computer.
- **Your computer has to stay awake.** When the connection breaks, the run goes on, but tests that need the app in that time can fail.
- **A failed test does not wait** to be carried on, as the app ends with the run.

It does not go with `--machines`, or with an app, services or `machine` in `everytest.yml` yet.

## Other ways to connect

Any command that takes a line for the shell of the machine as its last argument is a connection. `{name}` is the name of the machine:

```yaml machines.yml
office:
  machines: { linux: build-box }
  connection: { command: "tailscale ssh ci@{name}" }
```

For more than a command can do, [write a connection](/docs/write-a-connection/):

```yaml machines.yml
office:
  machines: { linux: build-box }
  connection: { plugin: ./tools/our-tunnel.mjs, host: "{name}.our-net" }
```

A command or plugin that `machines.yml` names runs on your computer with your rights. EveryTest asks you once before it runs one, for all commands of a group together, and again when the command or the file of the plugin has changed. Everyone in the team is asked on their own computer: what somebody else agreed to does not count for you.

## With an agent

The tool `run_tests` of the [MCP server](/docs/mcp/) takes `on` with the same names as `--on`; the other tools work on this computer. An agent can do all of the above, there or on the command line, but not agree to a command or plugin: that takes you, in a terminal. When a call is cancelled, the run goes on there, and `everytest attach` picks it up.

## In CI

Nobody can be asked in CI. There, EveryTest runs only commands and plugins whose checksum is in `everytest.lock`. It writes that file when you agree. Commit it.

The job needs an SSH key and a `known_hosts` file with the machine in it.

- **Review changes to `everytest.lock` like changes to code.** A pull request that changes it decides what runs in your CI, with the rights of that job.
- **Pull requests from forks get no machines of the team.** Do not give their jobs an SSH key or another way in: a test is a program, and whoever opens the pull request wrote it. GitHub gives such jobs no secrets, unless you use `pull_request_target` or turn that on.
