---
title: Write a connection
description: Teach EveryTest another way to reach a machine. A connection starts a program there and passes bytes both ways.
---

A connection does one thing: it starts a program on another machine and passes bytes in both directions. Files, results and everything else travel through that, and EveryTest takes care of them.

If a command does this already, you need no plugin: see [other ways to connect](/docs/remote/).

## Start from one that works

```sh
everytest plugin new connection tools/our-tunnel.mjs
everytest plugin check ./tools/our-tunnel.mjs
```

The first command writes a plugin in JavaScript that connects to your own computer. The second one runs the checks that EveryTest's own SSH plugin has to pass.

A plugin can be in any language. Name it in one of two ways:

- **By its path**, such as `./tools/our-tunnel.mjs`. It is a program that can be started; files that end in `.mjs` or `.js` are run with Node.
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

The `message` is what the user reads. The `code` is one of `timeout`, `invalid`, `unsupported`, `closed` and `internal`.

Requests can come before earlier ones are answered, and you may answer in any order. A request that takes long must not hold up the others.

### hello

The first request. Say what you are:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
{ "id": 1, "result": { "name": "tunnel", "version": "1.0.0", "protocol": 1, "kinds": ["connection"] } }
```

### open

Starts a session: one program on the machine. `options` has everything that `connection` has in `machines.yml`, except `plugin`. `directory` is the folder of that file.

```json
{ "id": 2, "method": "open", "params": { "directory": "/work/shop", "options": { "host": "build-box.our-net" } } }
{ "id": 2, "result": 1 }
```

Answer with a number that no other session has. It comes back as `session` in what follows. Several sessions can be open at once.

### call: start

Comes once in a session. `command` is one line for the shell of the machine. Pass it on as it is: it has quotes and `$` in it that are meant for the shell over there, not for one on this side.

```json
{ "id": 3, "method": "call", "session": 1, "action": "start", "params": { "command": "sh -c 'echo hello'" } }
{ "id": 3, "result": null }
```

Answer when the program is on its way. You need not wait until it runs.

### call: write

`data` has bytes for the stdin of the program, in base64.

```json
{ "id": 4, "method": "call", "session": 1, "action": "write", "params": { "data": "aGVsbG8K" } }
{ "id": 4, "result": null }
```

Answer when you can take more. The next `write` of a session comes only after that, so the bytes stay in order. Pass them on at once, even a single one.

Answer any other action with the code `unsupported`.

### close

The program is no longer needed. End it, on the other machine too, and forget the session. For most programs it is enough to close their stdin or the connection.

```json
{ "id": 5, "method": "close", "session": 1 }
{ "id": 5, "result": null }
```

### shutdown

End your program. No answer is needed. Do the same when stdin ends.

## The events

Events have no `id`. They say which session they are about:

| Event | `data` | When |
|---|---|---|
| `data` | `{ "data": "aGVsbG8K" }` | The program wrote this to its stdout, in base64. Send it at once and in order |
| `said` | `{ "text": "…" }` | The program wrote this to its stderr, or your tunnel has something to say. Shown when connecting fails |
| `ended` | `{ "code": 0 }` | The program ended. Comes after its last `data` |
| `ended` | `{ "lost": "build-box is gone" }` | The connection could not be made, or broke. The text says why |

```json
{ "event": "data", "session": 1, "data": { "data": "aGVsbG8K" } }
{ "event": "ended", "session": 1, "data": { "code": 0 } }
```

If the program is not there, the machine's shell says so on its stderr. Pass that on as `said`, and then `ended`: EveryTest uses it to find out what the machine runs.

## When the connection breaks

You need not connect again. Send `ended` with `lost`, and EveryTest opens a new session, or starts your program again if it stopped. The tests go on in the meantime, and nothing of their output is lost or shown twice.

Notice it when the other side is gone, as a cable that was pulled out says nothing. If your tunnel can send something by itself every few seconds, let it. EveryTest gives up on a connection that is silent for 15 seconds.

## Check it

```sh
everytest plugin check ./tools/our-tunnel.mjs host=build-box
```

What comes after the plugin are its options, as in `machines.yml`. All values are texts here. The check needs a machine that it can reach, copies EveryTest to it, and sees whether your plugin:

- refuses an action it does not know
- starts a program, and passes on every byte as it is
- passes on a single byte at once
- keeps two programs apart
- loses nothing when one side is slow
- goes on while a program never answers
- tells the end of a program, after its last byte
- ends the program when its session is closed
- carries on a run after your plugin was killed three times

## Use it

```yaml machines.yml
office:
  connection: { plugin: ./tools/our-tunnel.mjs, host: build-box }
```

```sh
everytest check --on office
```

EveryTest asks once whether it may run your plugin, and writes its version and checksum to `everytest.lock`. The checksum is that of this one file, so keep the plugin in one file. Everybody in the team is asked once too, and again when the file has changed. CI goes by `everytest.lock` alone, so [review changes to it like code](/docs/remote/).
