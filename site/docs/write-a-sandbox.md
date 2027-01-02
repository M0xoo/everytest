---
title: Write a sandbox
description: Let everytest.yml start a machine of your own for each run, such as a container, a virtual machine or one in your cloud.
---

> This is new and can still change.

With an [`everytest.yml`](/docs/everytest-yml/), a run can have a machine that is started for it alone. `vm` and `container` are ours. Yours is a program that starts such a machine, is the way to it, and leaves nothing of it behind.

## Start from one that works

```sh
everytest plugin new sandbox tools/our-machines.mjs
everytest plugin check ./tools/our-machines.mjs folder=check
```

The first command writes one in JavaScript that pretends: each of its machines is a folder of your computer. So it protects nothing until you change it. The second one checks that it does all that a run needs, and names what is wrong. Options come after the plugin, as `name=value`.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs` or `.js`, it has to be executable.

## Use it

```yaml everytest.yml
sandbox:
  machine: { plugin: ./tools/our-machines.mjs, folder: ../machines }
```

A path starts in the folder of that file, and a name without a path is the program `everytest-<name>`. All that is there beside `plugin` are the options. In `open`, `directory` is that folder, for paths among them. Keep machines on this computer outside of the project, as here: all files of the project are copied into each machine. EveryTest asks once in a terminal before it runs your program, and the answer goes into `everytest.lock`. An agent without a terminal can use `plugin check`, and a person has to agree before it can run the project.

`everytest sandbox` says whether there can be such a machine here, and starts none. If there can be none, a run stops and says why. It never goes on without the machine.

A program of your project starts machines on this computer only. With `--on`, the machine is started somewhere else, and that needs a plugin that comes with EveryTest.

## The messages

Your plugin is a [connection](/docs/write-a-connection/) that also starts the machine. That page has the messages `open`, `start`, `write` and `close`, and the events `data`, `said` and `ended`. This is what is different:

`hello` has two `kinds`, and `from` is among the options, as EveryTest fills it in. Without `from` in the list, no machine is kept, and every run does the setup. `about` is one line that people read before each run:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
{ "id": 1, "result": { "name": "our-machines", "version": "1.0.0", "protocol": 1, "kinds": ["connection", "sandbox"], "about": "a machine in our cloud", "options": [{ "name": "folder", "description": "Where the machines are" }, { "name": "from", "description": "The kept machine to begin as" }] } }
```

**Each session is a new machine.** Every `open` has all the options of `everytest.yml`. Refuse one that you do not know, and a limit that you cannot hold, with the code `invalid`: nobody should believe in a limit that is not there. Start the machine with the first `start`, not with `open`, as `everytest sandbox` opens a session only to ask.

```json
{ "id": 2, "method": "open", "params": { "directory": "/home/ada/shop", "options": { "folder": "../machines" } } }
{ "id": 2, "result": 1 }
```

**The machine is empty at first.** EveryTest copies itself and the project there through the connection. The machine needs a shell, and a home folder that programs can write to. If you close `/tmp`, leave `/tmp/everytest-sessions-<user id>` open: EveryTest listens on sockets there, as their paths have to be short. Others are in `TMPDIR`, or in `/tmp` itself if that path is long. Node.js is not copied: have it there, or let the `setup` install it.

**`close` takes all of it away:** the programs, the files and what else you made for it. Answer when nothing is left. EveryTest waits 5 seconds for that, so go on by yourself if it takes longer. Do the same when stdin ends, as after a crash nobody sends `close`.

A `call` can have three more actions. Answer those you do not have with the code `unsupported`:

| Action | `params` | What to do |
|---|---|---|
| `check` | None | Say whether this computer can start your machines. If not, fail with the reason and the code `invalid` |
| `keep` | `{ "name": "a-1" }` | Save the machine under that name, and end it. The session is only closed after that |
| `reach` | `{ "ports": [40865] }` | Say which [services](#services) your machine reaches by itself |

### Machines that are kept

A setup such as `npm ci` takes long, so EveryTest does it once and keeps the machine:

1. It opens a session with the option `from`, the name of the machine that it wants. The name changes with the project, the options and the files that the setup reads.
2. If you have none of that name, fail with the code `invalid`, in `open` or in `start`. EveryTest then opens a session without `from`, does the setup, and calls `keep` with the name.
3. If you have it, start a new machine that begins as the kept one was. Several runs can ask for it at once, and none may see what another changes. So start from a copy. Programs have to find their home under the same path as before: the setup runs again if the project is somewhere else. On one computer, two folders cannot have the same path at once. Then the second run gets another path and does its setup again.

```json
{ "id": 7, "method": "call", "session": 2, "action": "keep", "params": { "name": "a-1" } }
{ "id": 7, "result": null }
{ "id": 8, "method": "open", "params": { "directory": "/home/ada/shop", "options": { "folder": "../machines", "from": "a-1" } } }
{ "id": 8, "result": 3 }
```

Two runs can also keep the same name at once. Give the name only to a copy that is whole, and let the later one win. Nobody tells you when a kept machine is no longer needed: remove those that nothing began from for some days.

### Services

The [services](/docs/everytest-yml/#services) of a project run beside the machine, on ports of 127.0.0.1 of this computer. Before the tests, `reach` has those ports. Answer with the places of those that your machine reaches by itself:

```json
{ "id": 9, "method": "call", "session": 3, "action": "reach", "params": { "ports": [40865] } }
{ "id": 9, "result": { "places": { "40865": "172.17.0.3:5432" } } }
```

The tests still use 127.0.0.1:40865. EveryTest passes on the others, and all if you answer `unsupported`, through your `write` and `data`. That takes longer, and works with the network off.

### A place that stays

It need not be a machine. A plugin whose `kinds` have `connection`, `sandbox` and `stays` gives each run a place in which files are still there the next time. The sandbox of a run without `machine` is such a plugin, called `folder`. For one of these:

- EveryTest does not call `keep`. Each step of the setup runs again only when it has to.
- Set the variable `EVERYTEST_PLACE` for the program that you start, to a name with no `/` in it that no other run has at the time. EveryTest keeps the files of the project apart by it. Give a run the same name as the last one if you can, as its setup is there.
- After `close`, a failed test may go on waiting in it, for `everytest check` to carry on. Do not end what the program left running.
- `start` also has `here`: the same program and its arguments, for those that start it on this computer without a shell.

### A start that takes long

Say what you are doing with `said`, such as `{ "text": "Downloading the image, 40 %" }`. After 30 seconds without a word, EveryTest gives up.

### Limits

When a limit ends the machine, such as a time or a budget, send `ended` with `lost` and say which one:

```json
{ "event": "ended", "session": 3, "data": { "lost": "it reached its limit, minutes: 30" } }
```

The run then ends without a result, and no test counts as failed for it. A machine that is gone is not connected to again.

## Check it

`everytest plugin check` starts some machines, one or two at a time, and sees whether your plugin:

- can start a machine on this computer
- lets EveryTest write to its folder in `/tmp`
- does what [a connection](/docs/write-a-connection/#check-it) has to
- keeps two at once apart
- begins as new each time, or, with `stays`, has the same files the next time
- refuses to begin as one that it never kept
- goes on from what it kept, with the same home, and without what was changed after that
- leads to a port of this computer with the places that `reach` answers with, if it knows one for that port
- leaves nothing running after `close`, and when it is killed

It kills the plugin with a signal that no program can catch. So have another process that ends the machine when the plugin is gone. A program of a test can leave its process group, so look for all that runs in the machine.

One kept machine stays behind, with a name that begins with `check-`. The check cannot see how well your machines protect the computer: whether a test can read your files or reach your network is for you to try.
