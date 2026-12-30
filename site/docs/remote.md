---
title: Another machine
description: Run tests on a machine you have, with the output, results and reports of a local run.
---

> This is not in a release yet.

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

`linux`, `mac` and `windows` say what the machine is. In a group with several of them, tests go to `linux`; give a Mac a group of its own. **A Windows machine does not work yet**: setting EveryTest up there fails. You can leave `machines` out if the `connection` says enough.

## What the machine needs

- An SSH key that lets you in. EveryTest asks for no passwords: `ssh build-box` has to work without a question. Run it once first, so that your computer knows the machine, and unlock a key that has a passphrase with `ssh-add`.
- What your tests need: a browser, and Node if they import packages or Node's own modules, like `node:fs`. The login shell there has to find `node`.
- The packages of your project, if it has any. `node_modules` is not sent, as packages of one system may not run on another. The first run says in which folder to install them, such as `~/everytest/3f2a…/shop`. Install them again when the lock file has changed: EveryTest does not do it, and tests would run with the old ones.

EveryTest copies itself over the first time, and again when you have another version. Versions do not get in each other's way.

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
| Files that look like secrets and are not in Git: `.env`, `.envrc`, `.npmrc`, `.netrc`, SSH keys, and those that end in `.pem`, `.key`, `.crt`, `.cer`, `.p12`, `.pfx`, `.jks` or `.keystore` | Stay on your computer |
| Environment variables | Stay on your computer, except `CI`, `TZ`, `NO_COLOR` and `FORCE_COLOR` |

The output names the files that look like secrets and were not sent. If a test fails and asked for something that Git ignores, the end of the output says so. A test file that Git ignores and your config runs all the same, as with `respectGitIgnore: false`, makes the run fail and is named: send it with `git add -f`, or copy it to the machine once.

EveryTest knows secrets only by these names. **Every other file that Git does not ignore is sent**, such as `service-account.json`: put it in `.gitignore` to keep it here. In a folder without Git, everything goes except `node_modules` and files with these names.

What tests need of all this has to be on the machine: put a file such as `.env` into the folder of the project there, where it stays, and set a variable in the profile of the login shell, such as `~/.profile`. EveryTest there sees a changed variable only after it has had nothing to do for 15 minutes.

Files live in `~/everytest` on the machine. Install packages there once: they are kept between runs. A project that has not run there for 30 days is removed. EveryTest stays ready there for the next run and ends by itself after 15 minutes. `everytest stop` ends only what runs on your own computer.

Other accounts on the machine cannot read `~/everytest`. Everybody who uses the same account can.

Reports, traces, pictures and new snapshots come back. Reports have the paths of your computer, traces those of the machine. A file that you changed in the meantime is not overwritten. The output names the files of your project that tests changed.

Your own config says which folders are for results, and not the machine: anything else that Git ignores here stays as it is, and so do Git's own files and everything outside of the project.

## When the connection breaks

The run goes on. EveryTest connects again, for up to 10 minutes, and shows the output from where it stopped. If you closed the laptop or the terminal:

```sh
everytest attach
```

It shows the last run in this folder from its beginning, goes on with it if it is not over, and fetches its reports.

It works in the folder, and on the computer, where you started the run.

`Ctrl-C` stops the run on the machine too.

## Fix and carry on

A test that fails waits where it stopped, for 15 minutes. Fix it and run the same command again, as [on your own computer](/docs/carry-on/).

## Several runs at once

A second run of the same folder waits for the first one. Runs of different folders, and of different people, go on side by side, and share the ports, databases and other programs of the machine. Two apps on port 3000 get in each other's way, and with `reuseExistingServer` **your tests may run against the app of somebody else**. Give every project its own ports, or everybody their own machine.

## Several machines

Give a list, and a run goes to the first machine that answers, busy or not. The output says which one it is:

```yaml machines.yml
office:
  machines:
    linux: [{ ssh: build-box }, { ssh: old-box }]
```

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

A command or plugin that `machines.yml` names runs on your computer with your rights. EveryTest asks you once before it runs one, for each machine, and again when the command or the file of the plugin has changed. Everyone in the team is asked on their own computer: what somebody else agreed to does not count for you.

## With an agent

The [MCP server](/docs/mcp/) runs tests on this computer only. An agent uses the command line for another machine, and can do all of the above but agree to a command or plugin: that takes you, in a terminal.

## In CI

Nobody can be asked in CI. There, EveryTest runs only commands and plugins whose checksum is in `everytest.lock`. It writes that file when you agree. Commit it. With a list of machines, the file has only those that a run went to: agree to each of them once, for example with a group for each.

The job needs an SSH key and a `known_hosts` file with the machine in it. On a runner that starts empty, every job counts as a new project on the machine: it finds no packages from the job before, and its files stay there for 30 days. Keep `~/.cache/everytest/remote/computer` and the folder of the checkout the same between jobs to avoid both.

- **Review changes to `everytest.lock` like changes to code.** A pull request that changes it decides what runs in your CI, with the rights of that job.
- **Pull requests from forks get no machines of the team.** Do not give their jobs an SSH key or another way in: a test is a program, and whoever opens the pull request wrote it. GitHub gives such jobs no secrets, unless you use `pull_request_target` or turn that on.
