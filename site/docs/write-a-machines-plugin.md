---
title: Write a plugin for machines
description: Let a server of EveryTest start machines for its runs in a place of your own, such as your cloud or a rack in the office.
---

> This is not in a release yet.

With `everytest check --on everytest`, tests run on a machine that your [server](/docs/server/) starts for them and stops afterwards. The server decides who gets one, for how long, and in which order. Your plugin starts and stops them, and is the way to each.

## Start from one that works

```sh
everytest plugin new machines tools/our-machines.mjs
everytest plugin check ./tools/our-machines.mjs folder=check
```

The first command writes one in JavaScript that pretends: each of its machines is a file in a folder, and what runs on it runs on your computer. The second one checks that it does all that a server needs, and names what is wrong. It starts two machines for that, says first what they cost at most, and stops them at the end. Options come after the plugin, as `name=value`.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs`, `.js` or `.cjs`, it has to be executable.

## Use it

```yaml
machines: { plugin: ./tools/our-machines.mjs, folder: machines }
```

That is a line of `server.yml`. A path starts in the folder of that file. All that is there beside `plugin` are the options, which your plugin gets when it is opened. `{ secret: NAME }` stands for the variable `NAME` of the server, so that no password is in the file. Your plugin gets the value.

## The messages

The server starts your program once and keeps it running. It writes one request per line to its stdin, and reads an answer to each from its stdout, with the same `id`. Several requests can come before the first is answered, and the answers may come in any order. What you write to stderr is shown.

First comes `hello`. A plugin for machines is also a [connection](/docs/write-a-connection/), so it has two `kinds`. List `machine` among the options, as the server fills it in:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
```

```json
{ "id": 1, "result": { "name": "our-machines", "version": "1.0.0", "protocol": 1, "kinds": ["machines", "connection"], "options": [{ "name": "folder", "description": "Where it keeps which machines are on" }, { "name": "machine", "description": "The machine to connect to, which the server fills in" }] } }
```

Then `open` has the folder of `server.yml`, or with `plugin check` the one you are in, and the options. Answer with a number that no other session has, which comes back as `session`:

```json
{ "id": 2, "method": "open", "params": { "directory": "/srv/everytest", "options": { "folder": "machines" } } }
```

Without `machine` among the options, the session is the place that has the machines. It gets a `call` with one of these four:

| `action` | `params` | `result` |
|---|---|---|
| `offer` | None | What a machine has if nobody wishes something else, and the most it can cost: `processors`, `memory` in GB, `start` in dollars for each start, `minute` in dollars for each minute, and `least`, the seconds that are paid for at least |
| `start` | `owner`, `name`, `seconds`, `wants` | `{ "is_on": true }` once the machine can be used, and until then `{ "is_on": false }` |
| `stop` | `owner`, `name` | `{ "cost": 0.02 }` in dollars, or `{}` if you do not know |
| `list` | `owner` | The names of all machines of this owner that are on or start |

```json
{ "id": 3, "method": "call", "session": 1, "action": "start", "params": { "owner": "k3v9", "name": "m81x", "seconds": 3600, "wants": {} } }
{ "id": 3, "result": { "is_on": true } }
```

- **The server chooses the name.** So it can stop a machine of which it never heard that it started. `owner` is the server: several can use the same place, and none may see or stop the machines of another.
- **`start` comes again** until the machine is on. Answer within a minute, and say `false` if it takes longer. It can also come from another server with the same storage, or after your program was started again. If one with this name is there, do not start a second.
- **A machine ends by itself** after `seconds`, even if your program and the server are gone. Give that to your cloud as a limit, so that no machine is forgotten and paid for.
- **All machines taken?** Say `{ "is_on": false }`, and the run waits.
- **`wants`** can have `system` such as `linux` or `macos`, `processor` such as `arm64` or `x64`, `memory` as the least GB, `region` as your place calls it, and `labels`, a list of which the machine has to have all. `everytest check` has no way to say a wish yet, so for now it is empty unless a program of yours asks the server. Refuse a wish that you do not know or cannot meet, with the code `invalid`, so that nobody gets something else without a word. The run is told what you say.
- **Any other error of `start`** means that it can work later. The server tries again, and after three times tells the run that no machine could be started.
- **`stop`** also comes for a machine that is gone. That is no error.

Answer any other action with the code `unsupported`:

```json
{ "id": 4, "error": { "code": "unsupported", "message": "unsupported action fly" } }
```

### The way to a machine

An `open` with `machine` among its options is a connection to that machine. It gets `start` with a `command`, and `write`, and sends the events `data`, `said` and `ended`. [Write a connection](/docs/write-a-connection/) has all of it, and `plugin check` tries it on a machine that your plugin started. Give each machine a home folder of its own, as EveryTest puts itself and the project there.

```json
{ "id": 5, "method": "open", "params": { "directory": "/srv/everytest", "options": { "folder": "machines", "machine": "m81x" } } }
```

`close` ends a session. When stdin ends, end your program too. The machines stay on: the server may start again and ask for them.
