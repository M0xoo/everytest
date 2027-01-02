---
title: Write a publisher
description: A publisher is a plugin that shows people a repair that everytest fix has proven, such as in a draft pull request. This page has the messages and an example that works.
---

`everytest fix --propose` has a plugin [show a proven repair to people](/docs/fix/#a-draft-pull-request). Ours, `github`, opens a draft pull request. Write one of your own for another place.

```sh
everytest plugin new publisher tools/our-publisher.mjs
everytest plugin check ./tools/our-publisher.mjs to=repairs
everytest fix --agent command --option run='your-agent' --propose ./tools/our-publisher.mjs --propose-option to=repairs
```

The first line writes an example that works: it writes each repair to a file. The second sees whether your program is ready. It asks for no proposal, as people would get it.

## The messages

EveryTest starts your program and writes one JSON object per line to its stdin. It answers each on stdout. `hello` says what it is:

```json
{ "id": 1, "result": { "name": "our-publisher", "version": "1.0.0", "protocol": 1, "kinds": ["publisher"], "keeps": ["OUR_TOKEN"], "options": [{ "name": "to", "description": "The folder for the repairs" }], "actions": [{ "name": "propose", "kind": "act", "description": "Writes a repair to a file" }] } }
```

`keeps` names the variables of the environment that only your program gets. The agent and the tests that prove its repair run without them.

`open` gets the `directory` of the project and the `options`. It comes before the agent works, which can cost money. So fail here if a token is missing or the place is not there. Answer with a number of your choice, which comes back as `session`.

### propose

```json
{ "id": 3, "method": "call", "session": 1, "action": "propose", "params": { "base": "5d1f…", "onto": "main", "branch": "everytest/fix-3fa85f6457-9b2c11d0e4", "family": "everytest/fix-3fa85f6457-", "files": [{ "path": "tests/order.spec.ts", "content": "aW1wb3J0…", "executable": false }], "test": "order.spec.ts:3 › orders", "cause": "It fails every time since 3fa85f64 …", "seen": ["it checks no less than before"], "said": "The button is called Buy now." } }
```

- `base` is the commit that was repaired, and `onto` the branch it is on. In a CI there is often no branch, and `onto` is then missing.
- `branch` is a name for the repair. It is the same whenever this test is repaired for the same cause.
- `family` is what the names for all tests that broke with the same commit begin with. It is missing if that commit is not known. If a repair of the family is waiting already, leave this one.
- `files` are what changed, from the top of the repository. `content` is the whole file as base64, and `null` if the file is gone.
- `test`, `cause`, `seen` and `said` are plain text. They can hold anything that a page or an agent said, so show them in a way in which no link, name or command in them works.

Answer what came of it:

```json
{ "id": 3, "result": { "state": "opened", "url": "https://git.example.com/shop/12" } }
```

`state` is `opened`, `renewed` if it was there before, or `left` if nothing changed. With `left`, `why` says the reason to people.

Three rules keep people on your side. Never merge. Leave alone what a person has changed. Do not offer again what a person has closed.

Use `unsupported` for an action you do not know, `invalid` for a wrong option, and `internal` for the rest. Answer a method you do not know with `null`, as a later EveryTest may have more. All of that is in the [plugin protocol](/docs/protocol/).
