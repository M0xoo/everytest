---
title: Write a storage
description: Keep what a server of EveryTest knows in a place of your own, such as the database your company runs already.
---

> This is new and can still change.

A storage keeps the accounts, teams, projects, keys and runs of an [`everytest server`](/docs/server/), and its files, such as pictures. The one that comes with EveryTest writes all of it to an SQLite file. Yours can use any database that can change several entries together. A plugin can also be only for the [files](#only-the-files).

## Start from one that works

```sh
everytest plugin new storage tools/our-storage.mjs
everytest plugin check ./tools/our-storage.mjs file=check.json
```

The first command writes one in JavaScript that uses a JSON file. The second one checks that it does all that a server needs, and names what is wrong. It writes only keys and files whose names begin with `everytest-plugin-check/`, and removes them at the end. Options come after the plugin, as `name=value`.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs` or `.js`, it has to be executable.

## Use it

```yaml
storage: { plugin: ./tools/our-storage.mjs, file: everytest.json }
```

That is a line of `server.yml`. A path starts in the folder of that file. All that is there beside `plugin` are the options, which your plugin gets when it is opened. `{ secret: NAME }` stands for the variable `NAME` of the server, so that no password is in the file. Your plugin gets the value.

## The messages

The server starts your program once and keeps it running. It writes one request per line to its stdin, and reads an answer to each from its stdout, with the same `id`. Several requests can come before the first is answered, and the answers may come in any order. What you write to stderr is shown.

First comes `hello`. The answer says what your program is and which options it has:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
```

```json
{ "id": 1, "result": { "name": "our-storage", "version": "1.0.0", "protocol": 1, "kinds": ["storage", "files"], "options": [{ "name": "file", "description": "Where the entries are" }], "actions": [{ "name": "read", "kind": "read", "description": "An entry" }, { "name": "list", "kind": "read", "description": "The entries of a group" }, { "name": "write", "description": "Changes entries, all or none" }, { "name": "keep", "description": "Keeps a file" }, { "name": "fetch", "kind": "read", "description": "What is in a file" }, { "name": "drop", "description": "Removes files whose names begin alike" }] } }
```

Then `open` has the folder of `server.yml`, or with `plugin check` the one you are in, and the options. Answer with a number of your choice, which comes back as `session`:

```json
{ "id": 2, "method": "open", "params": { "directory": "/srv/everytest", "options": { "file": "everytest.json" } } }
```

An entry has a `key`, a `value` that can be any JSON of up to 300 KB, and a `version`, which is a whole number. A key is a group, a `/` and a name without one: `run/acme/17` is `17` in the group `run/acme`.

### read

Answers the entry, or `null` if there is none:

```json
{ "id": 3, "method": "call", "session": 1, "action": "read", "params": { "key": "account/7" } }
```

```json
{ "id": 3, "result": { "key": "account/7", "value": { "name": "ada" }, "version": 12 } }
```

### list

Answers the entries of a `group`, sorted by the bytes of their names in UTF-8. What is in `account/more` is not in the group `account`. It answers no more than `limit`, and only those whose names come after `after` if that is not `null`:

```json
{ "id": 4, "method": "call", "session": 1, "action": "list", "params": { "group": "account", "after": null, "limit": 500 } }
```

```json
{ "id": 4, "result": [{ "key": "account/7", "value": { "name": "ada" }, "version": 12 }] }
```

### write

```json
{ "id": 5, "method": "call", "session": 1, "action": "write", "params": { "changes": [{ "key": "account/7", "version": 12, "value": { "name": "Ada" }, "expires": null }, { "key": "account/8", "version": null, "value": { "name": "grace" }, "expires": null }] } }
```

`version` is the one that the entry has to have now, and `null` means that it must not be there. If this is wrong for any of the changes, do none of them and answer `false`. Otherwise do all and answer `true`. When several writes come at once, only one of those that name the same version may win: use a transaction. One write has at most 100 changes.

- A `value` of `null` removes the entry.
- Each change gives the entry a version that this key never had before, also after it was removed.
- `expires` is a time in seconds since 1970. From then on the entry counts as gone, for `read`, `list` and `write`.

### keep, fetch and drop

These are for files, such as the pictures of a run, and only for a plugin with `files` among its `kinds`. `keep` has a file of up to 9 MB in base64. Answer `null` once it is safe. One with the same name is replaced:

```json
{ "id": 6, "method": "call", "session": 1, "action": "keep", "params": { "name": "acme/shop/7/1.png", "bytes": "iVBORw0KGgo=", "expires": 1798550000 } }
```

`fetch` has the `name` and answers the bytes in base64, or `null` if there is no such file or it expired. `drop` has a `prefix` and removes all files whose names begin with it. If `for_good` is `true`, not even an old version of them may be left, such as a bucket can keep. Answer `null` to that too. Without `expires`, or if it is `null`, a file stays until it is dropped. One that expired has to be out of reach at once, and may leave the disk later. Several servers can use the same place, each with a program of yours: what one keeps must not get lost while another drops something else. The names look like paths and come from outside: do not use them as paths without making sure that they stay in your folder.

### copy, restore and room

These can be left out. With `copy` and `restore`, `everytest server backup` works with your plugin: `copy` has the path of a new `file` for all that you keep, and `restore` brings it back from there, everything or nothing. If something is there already, it refuses unless `replace` is true. `room` answers for how many more bytes there is room, or `null`. When that gets low, the server takes no new runs.

## Only the files

Databases are a costly place for pictures. A plugin whose `kinds` are `["files"]` keeps only those, with `keep`, `fetch` and `drop`, and another one keeps the entries:

```yaml
storage: { plugin: storage, file: everytest.db }
files: { plugin: ./tools/our-files.mjs, folder: files }
```

`everytest plugin new files tools/our-files.mjs` writes one that uses a folder, and `everytest plugin check ./tools/our-files.mjs folder=check` checks it.

## When something goes wrong

Answer with an error instead of a result:

```json
{ "id": 5, "error": { "code": "internal", "message": "the database does not answer" } }
```

Use `unsupported` for an action you do not know, `invalid` in `open` for a wrong option, and `internal` for the rest. `close`, with the `session` next to it as in `call`, and `shutdown` come at the end, and your program has to end when its stdin does. Answer a method you do not know with `null`, as a later EveryTest may have more. All of that is in the [plugin protocol](/docs/protocol/).
