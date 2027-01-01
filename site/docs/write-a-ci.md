---
title: Write a way in for CI
description: Let the jobs of any CI service send their runs to a server of EveryTest, without a key that somebody has to keep.
---

> This is not in a release yet.

A CI service can give each job a token that says which repository it belongs to. An [`everytest server`](/docs/server/) asks a plugin whether such a token is a true one. The plugin `oidc` does that for GitHub Actions, GitLab and every other service that speaks OpenID Connect. For anything else, write a plugin.

## Start from one that works

```sh
everytest plugin new ci tools/our-ci.mjs
everytest plugin check ./tools/our-ci.mjs key=anything
```

The first command writes a plugin in JavaScript for a CI service that signs its tokens with a key. The second one checks it as far as that goes without a job: above all that it refuses a token that nobody signed. Then try it with a server and a real job.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs`, `.js` or `.cjs`, it has to be executable.

## Use it

```yaml
ci:
  acme:
    plugin: ./tools/our-ci.mjs
    key: { secret: CI_KEY }
```

This goes into `server.yml`. A path starts at the folder of that file, and without a path it is the name of a program `everytest-<name>`. All but `plugin` is yours, and comes to `open` as `options`. `{ secret: NAME }` stands for the variable `NAME` of the server, so that no password is in the file. Your plugin gets the value.

The job puts its token into the variable `EVERYTEST_ID_TOKEN`, next to `EVERYTEST_SERVER` and `EVERYTEST_PROJECT`, and runs `everytest check`. An owner allows the repository once: `everytest cloud allow acme/shop --to acme`. [The page of the server](/docs/server/#from-ci-without-a-key) has the rest.

## Messages

Each line on your program's stdin is a request with an `id`. Write one line of JSON as the answer to each to its stdout, with the same `id`. What you write to stderr is shown.

First comes `hello`. The answer says what your program is and which options it has:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
```

```json
{ "id": 1, "result": { "name": "our-ci", "version": "1.0.0", "protocol": 1, "kinds": ["ci"], "options": [{ "name": "key", "description": "The key that the service signs with" }], "actions": [{ "name": "check", "description": "Which repository a job belongs to" }] } }
```

Then `open` has the folder of `server.yml` as `directory`, and the `options`. Answer with a number of your choice, which comes back as `session`.

### check

A job wants to send a run. `token` is what it brought, and `audience` is the address of the server:

```json
{ "id": 3, "method": "call", "session": 1, "action": "check", "params": { "token": "eyJhbGci…", "audience": "https://tests.acme.com" } }
```

```json
{ "id": 3, "result": { "repository": "acme/shop", "id": "7" } }
```

`repository` is its name with all it is in. `id` has to stay the same when the repository is renamed, and must never go to another one. Both are texts.

**Anybody can send a token.** Before you answer, see that the service signed it, that it was made for `audience`, and that it has not ended. The server believes what you answer.

Otherwise answer with the code `invalid`. Whoever sent the token reads the message:

```json
{ "id": 3, "error": { "code": "invalid", "message": "the token is too old" } }
```

### ready

`everytest server check` asks with this whether you can reach what you check the tokens with. Answer `null`, or an error that says why not. You can leave it out:

```json
{ "id": 4, "method": "call", "session": 1, "action": "ready" }
```

Use `unsupported` for an action you do not know, and `internal` for the rest, such as a service that does not answer. `close` and `shutdown` come at the end, and your program has to end when its stdin does. Answer a method you do not know with `null`, as a later EveryTest may have more. All of that is in the [plugin protocol](/docs/protocol/).
