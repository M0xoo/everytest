---
title: Write a way to sign in
description: Let people sign in to a server of EveryTest with whatever knows them already.
---

> This is new and can still change.

People sign in to an [`everytest server`](/docs/server/) in their browser. The plugin `oauth` does that with GitHub, GitLab, Google, Microsoft and every other service that speaks OAuth 2. For anything else, such as SAML or a page of your own, write a plugin.

## Start from one that works

```sh
everytest plugin new sign-in tools/our-sign-in.mjs
everytest plugin check ./tools/our-sign-in.mjs page=https://acme.com/sign-in key=anything
```

The first command writes a plugin in JavaScript for a page of your own that knows people already and signs what it says with a key. The second one checks it as far as that goes without a person: above all that nobody is signed in who brings no proof. Then try it with a server: opening `/v1/sign-in/acme` there begins a sign-in with `acme`, and `/v1/me` says who is signed in. With curl, keep the cookies.

Any other language works too: EveryTest runs your program and speaks in lines of JSON with it. If its name does not end in `.mjs`, `.js` or `.cjs`, it has to be executable.

## Use it

```yaml
sign-in:
  acme:
    plugin: ./tools/our-sign-in.mjs
    title: Acme
    page: https://acme.com/sign-in
    key: { secret: SIGN_IN_KEY }
```

That is a part of `server.yml`. `acme` is a name of your choice, and `title` is what people read. The rest are the options that your plugin gets when it is opened. `{ secret: NAME }` stands for the variable `NAME` of the server, so that no password is in the file. Your plugin gets the value.

## The messages

The server starts your program once and keeps it running. It writes one request per line to its stdin, and reads an answer to each from its stdout, with the same `id`. What you write to stderr is shown.

First comes `hello`. The answer says what your program is and which options it has:

```json
{ "id": 1, "method": "hello", "params": { "protocol": 1 } }
```

```json
{ "id": 1, "result": { "name": "our-sign-in", "version": "1.0.0", "protocol": 1, "kinds": ["sign-in"], "options": [{ "name": "page", "description": "The page that knows people" }], "actions": [{ "name": "begin", "description": "Where the browser has to go" }, { "name": "finish", "description": "Who came back" }] } }
```

Then `open` has the folder of `server.yml` as `directory`, and the `options`. Answer with a number of your choice, which comes back as `session`. Many people can sign in during one session, also at the same time.

### begin

Somebody wants to sign in. Answer the `url` of the page where their browser has to go:

```json
{ "id": 3, "method": "call", "session": 1, "action": "begin", "params": { "back": "https://tests.acme.com/v1/signed-in/acme", "state": "kX2v…" } }
```

```json
{ "id": 3, "result": { "url": "https://acme.com/sign-in?back=…&state=kX2v…", "kept": "kX2v…" } }
```

The page has to send the browser to `back` with `state` in the address, unchanged. `kept` is a text that you get again in `finish`. The server does not send it to the browser, so it can be a secret that only your program and the page know. A page that signs what it says needs no secret: let `kept` be `state`, as here, and have the page sign that too.

### finish

The browser came back. `query` has all that it brought in the address:

```json
{ "id": 4, "method": "call", "session": 1, "action": "finish", "params": { "back": "https://tests.acme.com/v1/signed-in/acme", "kept": "kX2v…", "query": { "state": "kX2v…", "id": "7", "name": "ada", "proof": "9f3a…" } } }
```

```json
{ "id": 4, "result": { "id": "7", "name": "ada" } }
```

`id` has to stay the same for a person when they change their name, and must never go to somebody else. `name` is for people to read.

The server lets nobody get this far whose `state` it did not give out, or who comes with it a second time.

**Anybody can write into `query`.** Believe it only with a proof, such as a signature that includes `kept`, or an answer that your program gets from the service itself. The server believes what you answer.

If they are not signed in, answer with the code `invalid`. The person reads the message:

```json
{ "id": 4, "error": { "code": "invalid", "message": "Nobody agreed to this" } }
```

Use `unsupported` for an action you do not know, and `internal` for the rest. `close` and `shutdown` come at the end, and your program has to end when its stdin does. Answer a method you do not know with `null`, as a later EveryTest may have more. All of that is in the [plugin protocol](/docs/protocol/).
