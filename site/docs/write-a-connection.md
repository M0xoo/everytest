---
title: Write a connection
description: Teach EveryTest another way to reach a machine. A connection starts a program there and passes bytes both ways.
---

> This is new and can still change.

A connection does one thing: it starts a program on another machine and passes bytes in both directions. Files, results and everything else travel through that, and EveryTest takes care of them.

If a command does this already, you need no plugin: see [other ways to connect](/docs/remote/).

## Start from one that works

```sh
everytest plugin new connection tools/our-tunnel.mjs
everytest plugin check ./tools/our-tunnel.mjs
```

The first command writes a plugin in JavaScript that connects to your own computer. The second one runs the checks that EveryTest's own SSH plugin has to pass.

A plugin can be in any language. Name it in one of two ways:

- **By its path**, such as `./tools/our-tunnel.mjs`. It is a program that can be started (`chmod +x`); files that end in `.mjs` or `.js` are run with Node.
- **By its name**, such as `tunnel`. That is a program called `everytest-tunnel` in a folder on your `PATH`.

## The messages

EveryTest starts your program once and writes one request per line to its stdin, in JSON. Your program writes answers and events to stdout, also one per line. What it writes to stderr is shown to the user.

Every request has an `id`. The answer has the same `id`, and either a `result` or an `error`:

```json
{ "id": 4, "result": null }
```

```json
{ "id": 4, "error": { "code": "closed", "message": "build-box is gone" } }
```

The `message` is what the user reads. Say in it what they can do. The `code` is for programs:

| Code | When |
|---|---|
| `invalid` | An option is missing or wrong |
| `unsupported` | There is no such action |
| `closed` | The session or the connection is over |
| `timeout` | Something took too long |
| `internal` | Anything else |

If the machine was reached before, EveryTest tries again for up to 10 minutes. If it was not, it shows the message and stops. `invalid` as the answer to `open` or `start` always stops it: say that when trying again is no use, for example because the machine is gone for good.

Requests can come before earlier ones are answered, and you may answer in any order. A request that takes long must not hold up the others.

### hello

The first request. Say what you are:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
{ "id": 1, "result": { "name": "tunnel", "version": "1.0.0", "protocol": 1, "kinds": ["connection"],
  "options": [{ "name": "host", "description": "The machine" }] } }
```

`options` lists what can be set in `machines.yml`. EveryTest refuses anything else, and names the option that was meant.

### open

Starts a session: one program on the machine. `options` has everything that `connection` has in `machines.yml`, except `plugin`. `directory` is the folder of that file, or the current folder in `everytest plugin check`.

```json
{ "id": 2, "method": "open", "params": { "directory": "/work/shop", "options": { "host": "build-box.our-net" } } }
{ "id": 2, "result": 1 }
```

Check the options here. You may connect here or in `start`. Answer with a number that no other session has. It comes back as `session` in what follows. Several sessions can be open at once.

### call: start

Comes once in a session. `command` is one line for the shell of the machine. Pass it on as it is: it has quotes and `$` in it that are meant for the shell over there, not for one on this side.

```json
{ "id": 3, "method": "call", "session": 1, "action": "start", "params": { "command": "sh -c 'echo hello'" } }
{ "id": 3, "result": null }
```

Answer when the program is on its way. You need not wait until it runs. If you find out later that it cannot be reached, send `ended` with `lost`.

If you write the other side yourself too: start the command in the home folder of the user, with the `HOME` and `PATH` that they have there, as an SSH server does.

### call: write

`data` has bytes for the stdin of the program, in base64.

```json
{ "id": 4, "method": "call", "session": 1, "action": "write", "params": { "data": "aGVsbG8K" } }
{ "id": 4, "result": null }
```

Answer when you can take more. The next `write` of a session comes only after that, so the bytes stay in order. Pass them on at once, even a single one.

Answer any other action with the code `unsupported`.

### close

The program is no longer needed. End it, on the other machine too, and forget the session. For most programs it is enough to close their stdin or the connection. You may also kill it with its process group: the tests run in a process of their own, which stays.

Send nothing about the session from then on, not even `ended`. A `write` that still waits can be answered with the code `closed`.

```json
{ "id": 5, "method": "close", "session": 1 }
{ "id": 5, "result": null }
```

### shutdown

End your program. No answer is needed. Do the same when stdin ends.

## The events

Events have no `id`. They say which session they are about. Pieces can have any size and need not end with a line:

| Event | `data` | When |
|---|---|---|
| `data` | `{ "data": "aGVsbG8K" }` | The program wrote this to its stdout, in base64. Send it at once and in order |
| `said` | `{ "text": "…" }` | The program wrote this to its stderr, or your tunnel has something to say. Shown when connecting fails or takes long |
| `ended` | `{ "code": 0 }` | The program ended. Comes after its last `data` |
| `ended` | `{ "lost": "build-box is gone" }` | The connection could not be made, or broke. The text says why |

```json
{ "event": "data", "session": 1, "data": { "data": "aGVsbG8K" } }
{ "event": "ended", "session": 1, "data": { "code": 0 } }
```

A program that was ended by a signal has the code 128 + the number of the signal, as in a shell. If something that it started still holds its stdout open, do not wait for that: send `ended` a second after the program ended.

If it takes long until the program runs, say what you are doing: after 30 seconds without a word, EveryTest gives up.

If the program is not there, the machine's shell says so on its stderr. Pass that on as `said`, and then `ended`: EveryTest uses it to find out what the machine runs.

## When the connection breaks

You need not connect again. Send `ended` with `lost`, and EveryTest opens a new session, or starts your program again if it stopped. The tests go on in the meantime, and nothing of their output is lost or shown twice.

A cable that was pulled out says nothing. You need not notice that: the program over there sends a sign of life every 2 seconds, and EveryTest closes a session in which no `data` came for 15 seconds. If your tunnel can check its own connection, let it, as it can say better what is wrong.

## A machine for each run

A connection whose `kinds` also has `sandbox` can start the machine for [`everytest.yml`](/docs/everytest-yml/):

```yaml everytest.yml
sandbox:
  machine: { plugin: ./tools/our-machines.mjs, memory: 4096 }
```

- Every session is a new machine, of which nothing is left once `close` is answered.
- Refuse an option that you do not know, and a limit that you cannot hold, with the code `invalid`. EveryTest shows your message and runs nothing.
- Three more actions, all optional. Answer `unsupported` to those you do not have:

| | |
|---|---|
| `check` | Whether this computer can start your machines. If not, fail with the reason. `everytest sandbox` asks this |
| `keep` | Gets `{ "name": "a-1" }`, after the setup. Save the machine under that name, and end it. A later session with the option `from: a-1` begins as that machine was, however many there are at once. If you no longer have it, fail with `invalid`, and EveryTest does the setup again |
| `reach` | Gets `{ "ports": [40865] }`: [services](/docs/everytest-yml/#services) on 127.0.0.1 of this computer. Answer `{ "places": { "40865": "172.17.0.3:5432" } }` for those that your machine reaches by itself. The tests still use 127.0.0.1:40865, and EveryTest passes on the others through your `write` and `data`, which takes longer |

- When a limit ends the machine, send `ended` with `lost` and say which one. The run then ends without a result.
- If you list your options, list `from` as well, or EveryTest neither keeps nor asks for a machine.
- `hello` can also have `about`: one line about your sandbox that people read before each run.

It need not be a machine. A plugin whose `kinds` have `connection`, `sandbox` and `stays` gives each run a place in which files are still there the next time. The sandbox of a run without `machine` is such a plugin, called `folder`. For one of these:

- EveryTest does not call `keep`. Each step of `setup` runs again only when it has to.
- Set the variable `EVERYTEST_PLACE` for the program that you start, to a name with no `/` in it that no other run has at the time. EveryTest keeps the project's files apart by it. Give a run the same name as the last one if you can, as its setup is there.
- After `close`, a failed test may go on waiting in it, for `everytest check` to carry on. Do not end what the program left running.
- `start` also has `here`: the same program and its arguments, for those that start it on this computer without a shell.

## Check it

```sh
everytest plugin check ./tools/our-tunnel.mjs host=build-box
```

What comes after the plugin are its options, as in `machines.yml`. Numbers, `true` and `false` are what they are there, and everything else is a text. The check needs a machine that it can reach and copies EveryTest to it. As after a run, a session stays ready there and ends after 15 minutes. It also kills your plugin on purpose, and says then that the connection is lost. It sees whether your plugin:

- says which options it has
- refuses an action it does not know
- passes on what a program writes to its stderr, and the code it ends with, also after a signal
- starts a program, and passes on every byte as it is
- passes on a single byte at once
- keeps two programs apart
- loses nothing when one side is slow
- goes on while a program never answers
- tells the end of a program, after its last byte
- ends the program when its session is closed
- carries on a run after your plugin was killed three times

Instead of the last two, for a sandbox it sees whether your plugin:

- can start one on this computer
- keeps two at once apart
- begins as new each time, or, with `stays`, has the same files the next time
- goes on from what it kept, without what was changed after that
- leaves nothing running after `close`, and when it is killed

## Use it

```yaml machines.yml
office:
  connection: { plugin: ./tools/our-tunnel.mjs, host: build-box }
```

```sh
everytest check --on office
```

EveryTest asks once in a terminal whether it may run your plugin, also if it is on your `PATH`, and writes its version and checksum to `everytest.lock`. Everybody in the team is asked once too, and again when the plugin has changed. CI goes by `everytest.lock` alone, so [review changes to it like code](/docs/remote/).

All that EveryTest hears from the machine comes through your connection, also whether the tests passed. One that changes the bytes can change the result, so use those you trust.

The checksum is that of the file you name. For a plugin of several files, name its folder, `./tools/our-tunnel`, and call the program in it `plugin.mjs`, or `plugin` if it is no script. The checksum then covers every file in the folder, so one that was copied only in part does not run. Have the plugin write its own files somewhere else.

## The machine of a server

With [`--on everytest`](/docs/server/) a server gives each run a machine. Our plugin `cloud` reaches it, and yours can take its place:

```yaml machines.yml
everytest:
  machines: server
  connection: { plugin: ./tools/our-way.mjs }
```

It is a connection like any other. Besides what you write there, its `options` have:

| | |
|---|---|
| `server` | The address of the server, such as `https://tests.acme.com` |
| `run` | The id of the run |
| `key` | What lets this run in. Keep it out of files, errors and what you print |

List them in `hello` as well. The least work is to start `everytest-cloud`, which is next to `everytest`, and to pass on each line. To do it all yourself, ask the server where the machine is, for each program that is to run there:

```http
POST /v1/runs/<run>/reach
Authorization: Bearer <key>
```

The answer is `{ "is_on": false }` until the machine is on, so ask again half a second later. Then it has `reach`:

```json
{ "is_on": true, "reach": { "url": "https://…", "headers": { "…": "…" } } }
```

Open a WebSocket to `url` with those `headers`. First send a text, `{ "command": "…" }`. From then on, messages in bytes are the stdin of the program, and its stdout on the way back. The machine also sends texts:

- `{ "said": "…" }` is what the program wrote to its stderr.
- `{ "ended": { "code": 0 } }` is the last one.

A text comes at least every 5 seconds, also an empty `{}`. If nothing comes for 15 seconds, the machine is gone: send `ended` with `lost`.

If there is no `reach` although the machine is on, only the server can reach it. Leave those machines to `everytest-cloud`.
