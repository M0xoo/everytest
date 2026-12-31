---
title: Write an agent
description: A plugin that has an agent work for everytest fix, in any language, with JSON over stdin and stdout.
---

`everytest fix` has an agent [repair a failed test](/docs/fix/). The plugin `command` runs any command that reads its task from stdin. Write one of your own for an agent that is reached in another way, or to say what it used.

```sh
everytest plugin new agent tools/our-agent.mjs
everytest plugin check ./tools/our-agent.mjs run='your-agent'
everytest fix --agent ./tools/our-agent.mjs --option run='your-agent'
```

The first line writes an example that works. The second sees whether it still does. For that it gives the agent a very small task, twice, so a paid agent uses a little.

## The messages

EveryTest starts your program and writes one JSON object per line to its stdin. It answers each on stdout. `hello` says what it is:

```json
{ "id": 1, "result": { "name": "our-agent", "version": "1.0.0", "protocol": 1, "kinds": ["agent"], "options": [{ "name": "run", "description": "The command of the agent" }], "actions": [{ "name": "work", "kind": "act", "description": "Does a task in a folder" }] } }
```

`open` gets the `directory` of the project and the `options`. Answer with a number of your choice, which comes back as `session`.

### work

```json
{ "id": 3, "method": "call", "session": 1, "action": "work", "params": { "folder": "/tmp/everytest-proof-7-0", "task": "A test of the project in this folder fails. …", "tools": [{ "name": "everytest", "command": ["/usr/local/bin/everytest", "mcp"] }] } }
```

- `folder` is where the agent works, and all it may change.
- `task` is a text for the agent. Pass it on as it is: what a page or a log said is marked in it as data.
- `tools` are servers of the Model Context Protocol that speak over stdin and stdout. Leave them out if your agent takes none.

Tell people what happens meanwhile, as often as you like:

```json
{ "session": 1, "event": "step", "data": { "text": "Reads orders.spec.ts" } }
```

Answer when the agent has ended:

```json
{ "id": 3, "result": { "said": "The button is called Buy now.", "tokens": 18200, "cost": 0.11 } }
```

If it could not work at all, for example without a key, answer with an error, so that nobody takes it for an agent that found nothing to repair.

`said` are its last words. `tokens` and `cost`, in dollars, can be left out. If the repair is refused, `work` comes a second time in the same session, and says why. An agent that remembers can go on from there.

Your program gets the environment that EveryTest was started in, so read a key from a variable there. Never put it in `step`, `said` or an error: people see all three.

### close

`close` can come while the agent works, as its time is over. End it with all that it started, and do the same when your stdin ends. EveryTest waits a moment, and then ends your program and what it started.

The answer of an agent changes no result. Whether a repair is right, EveryTest finds out by itself.

Use `unsupported` for an action you do not know, `invalid` for a wrong option, and `internal` for the rest. Answer a method you do not know with `null`, as a later EveryTest may have more. All of that is in the [plugin protocol](/docs/protocol/).
