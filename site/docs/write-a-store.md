---
title: Write a store
description: Keep what a server of EveryTest knows in a place of your own, such as the database your company runs already.
---

> This is not in a release yet.

A store keeps the accounts, teams, projects, keys and runs of an [`everytest server`](/docs/server/). The one that comes with EveryTest writes them to an SQLite file. Yours can keep them in any database that can change several entries together.

## Start from one that works

```sh
everytest plugin new store tools/our-store.mjs
everytest plugin check ./tools/our-store.mjs file=check.json
```

The first command writes a store in JavaScript that uses a JSON file. The second one checks that it does all that a server needs, and names what is wrong. It writes only keys and files whose names begin with `everytest-plugin-check/`, and removes them at the end. Options come after the plugin, as `name=value`.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs`, `.js` or `.cjs`, it has to be executable.

## Use it

```yaml
store: { plugin: ./tools/our-store.mjs, file: everytest.json }
```

That is a line of `server.yml`. A path starts in the folder of that file. All that is there beside `plugin` are the options, which your plugin gets when it is opened. Do not write a password there: take the name of a variable as the option, and read that one.

## The messages

The server starts your program once and keeps it running. It writes one request per line to its stdin, and reads an answer to each from its stdout, with the same `id`. Several requests can come before the first is answered, and the answers may come in any order. What you write to stderr is shown.

First comes `hello`. The answer says what your program is and which options it has:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
```

```json
{ "id": 1, "result": { "name": "our-store", "version": "1.0.0", "protocol": 1, "kinds": ["store"], "options": [{ "name": "file", "description": "Where the entries are" }], "actions": [{ "name": "read", "description": "An entry" }, { "name": "list", "description": "Entries whose keys begin alike" }, { "name": "write", "description": "Changes entries, all or none" }, { "name": "keep", "description": "Keeps a file" }, { "name": "fetch", "description": "What is in a file" }, { "name": "drop", "description": "Removes files whose names begin alike" }] } }
```

Then `open` has the folder of `server.yml` and the options. Answer with a number of your choice, which comes back as `session`:

```json
{ "id": 2, "method": "open", "params": { "directory": "/srv/everytest", "options": { "file": "everytest.json" } } }
```

An entry has a `key`, a `value` that can be any JSON, and a `version`, which is a whole number.

### read

Answers the entry, or `null` if there is none:

```json
{ "id": 3, "method": "call", "session": 1, "action": "read", "params": { "key": "account/7" } }
```

```json
{ "id": 3, "result": { "key": "account/7", "value": { "name": "ada" }, "version": 12 } }
```

### list

Answers the entries whose keys begin with `prefix`, sorted by the bytes of the keys in UTF-8. It answers no more than `limit`, and only those after the key `after` if that is not `null`:

```json
{ "id": 4, "method": "call", "session": 1, "action": "list", "params": { "prefix": "account/", "after": null, "limit": 500 } }
```

### write

```json
{ "id": 5, "method": "call", "session": 1, "action": "write", "params": { "changes": [{ "key": "account/7", "version": 12, "value": { "name": "Ada" }, "expires": null }, { "key": "account/8", "version": null, "value": { "name": "grace" }, "expires": null }] } }
```

`version` is the one that the entry has to have now, and `null` means that it must not be there. If this is wrong for any of the changes, do none of them and answer `false`. Otherwise do all and answer `true`. When several writes come at once, only one of those that name the same version may win: use a transaction.

- A `value` of `null` removes the entry.
- Each change gives the entry a version that this key never had before, also after it was removed.
- `expires` is a time in seconds since 1970. From then on the entry counts as gone, for `read`, `list` and `write`.

### keep, fetch and drop

These are for files, such as the pictures of a run. `keep` has a file in base64. Answer `null` once it is safe. One with the same name is replaced:

```json
{ "id": 6, "method": "call", "session": 1, "action": "keep", "params": { "name": "acme/shop/7/1.png", "bytes": "iVBORw0KGgo=", "expires": 1798550000 } }
```

`fetch` has the `name` and answers the bytes in base64, or `null` if there is no such file or it expired. `drop` has a `prefix` and removes all files whose names begin with it, for good. The names look like paths and come from outside: do not use them as paths without making sure that they stay in your folder.

## When something goes wrong

Answer with an error instead of a result:

```json
{ "id": 5, "error": { "code": "internal", "message": "the database does not answer" } }
```

Use `unsupported` for an action you do not know, `invalid` in `open` for a wrong option, and `internal` for the rest. `close` and `shutdown` come at the end, and your program has to end when its stdin does. Answer a method you do not know with `null`, as a later EveryTest may have more. All of that is in the [plugin protocol](/docs/protocol/).
