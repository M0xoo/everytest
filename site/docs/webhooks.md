---
title: Webhooks
description: Have your server tell other programs when a run fails, passes again or is stopped.
---

> This is new and can still change.

A webhook is an address of yours that [your server](/docs/server/) calls when something happens in the runs of a project. A project can have 5, and only owners see and change them.

## Make one

```sh
curl https://tests.acme.com/v1/accounts/acme/projects/shop/webhooks \
  -H "Authorization: Bearer $TOKEN" \
  -d '{ "url": "https://hooks.acme.com/tests", "events": ["run.failed", "run.recovered"] }'
```

`TOKEN` is your own sign-in, not the key of a project. The answer has the `secret` that messages are signed with. It is shown this once. Without `events` the address gets all of them:

| | |
|---|---|
| `run.started` | The first events of a run are here |
| `run.passed` | It passed |
| `run.failed` | It failed. `failures` says why, for the first 10 reasons |
| `run.stopped` | Somebody stopped it, nothing was heard of it for a minute, or it got no machine. `run.why` says which |
| `run.recovered` | It passed, and the run before it on the same branch failed. Comes besides `run.passed` |
| `test.flaky` | Tests failed and passed when they were tried again. `flaky` names the first 20 |

## Tell a channel

Make an [incoming webhook](https://docs.slack.dev/messaging/sending-messages-using-incoming-webhooks/) in Slack. It can write to one channel and read nothing. Whoever runs the server adds this to `server.yml`:

```yaml
chats:
  slack: { plugin: slack }
```

Then make a webhook with the address that Slack gave you:

```sh
curl https://tests.acme.com/v1/accounts/acme/projects/shop/webhooks \
  -H "Authorization: Bearer $TOKEN" \
  -d '{ "url": "https://hooks.slack.com/services/…", "chat": "slack" }'
```

The channel hears when `main` fails and when it passes again, and nothing in between. Name another branch as `branch`, or other `events`. Every webhook can have a `branch`.

Channels of Microsoft Teams and Discord work the same way, with the plugins `teams` and `discord`. In Teams, make the address with the workflow that posts to a channel when a webhook request is received. In Discord it is an [incoming webhook](https://support.discord.com/hc/en-us/articles/228383668-Intro-to-Webhooks) of the channel.

> Made after the documentation of Slack, Microsoft and Discord, and tested with stand-ins only. Nobody has tried yet whether a real channel takes these messages, and how it shows them.

For another chat, write a plugin with `chat` among its `kinds`. It gets the action `write` with the `message` below, and answers as `body` what the address of the channel takes.

## What arrives

A `POST` with JSON:

```json
{
  "id": "e_…",
  "type": "run.failed",
  "version": 1,
  "at": 1798700000000,
  "page": "https://tests.acme.com/runs/r_…",
  "run": { "id": "r_…", "project": "shop", "branch": "main", "state": "failed", "tests": 12, "failed": 1 },
  "previous": { "run": "r_…", "state": "passed" },
  "failures": [{ "titles": ["shop", "pays"], "file": "shop.spec.ts", "line": 3, "error": "no button", "tests": 1 }]
}
```

`run` has more fields than shown here. `previous` is the run that finished before this one on the same branch. The same [passwords](/docs/failures/) are hidden as in the run. Titles and errors come from your tests, so treat them as text and never as HTML or a command.

Answer with a status from 200 to 299 within 5 seconds, and do the work afterwards. Any other answer counts as a failure, a redirect too. Then the message is sent again after 10 seconds, 1 minute, 10 minutes, 1 hour, 6 hours and a day.

A message can arrive twice, and later than one that was sent after it. The same `id` is the same message, and `at` says when it happened.

## Check that it is genuine

Messages are signed as [Standard Webhooks](https://www.standardwebhooks.com) says, which has libraries for many languages. Without one, in Node:

```js
import { createHmac, timingSafeEqual } from 'node:crypto';

function isGenuine(headers, body, secret) {
  const time = headers['webhook-timestamp'];
  if (!(Math.abs(Date.now() / 1000 - time) <= 300)) return false;
  const signed = createHmac('sha256', Buffer.from(secret.replace('whsec_', ''), 'base64'))
    .update(`${headers['webhook-id']}.${time}.${body}`)
    .digest('base64');
  const right = Buffer.from(`v1,${signed}`);
  return headers['webhook-signature'].split(' ').some(given => {
    const got = Buffer.from(given);
    return got.length === right.length && timingSafeEqual(got, right);
  });
}
```

`body` is the text as it came, before it is read as JSON. A message older than 5 minutes is refused, so nobody can keep one and send it later.

## Past messages

Each of these addresses follows the one of the project's webhooks, `/v1/accounts/acme/projects/shop/webhooks`:

| | |
|---|---|
| `GET /` | The webhooks, and what became of the newest message of each |
| `DELETE /{id}` | Ends one |
| `GET /{id}/deliveries` | What was sent, the newest first, with every try. `?limit=` takes up to 100; `next` in the answer is what `?after=` takes for the page after it |
| `POST /{id}/deliveries/{delivery}/again` | Sends one again, with the same `id` |

Messages are kept as long as their run, and are deleted with it.

## Addresses in your own network

The server only calls `https://` addresses that anybody can reach, so that nobody uses it to look into the network it is in. If you run it yourself and your tools are in that network, allow it in `server.yml`:

```yaml
private-webhooks: true
```

Then `http://` works too, and so does the proxy that the server's environment names.
