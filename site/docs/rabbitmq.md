---
title: RabbitMQ
description: See every message your app sends through RabbitMQ, without taking it away from anybody.
short: RabbitMQ
---

## A test

Name a server:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { rabbitmqOptions: { server: process.env.RABBITMQ_URL ?? 'rabbitmq:4' } },
});
```

```ts tests/mails.spec.ts
import { test, expect } from 'everytest';

test('sends a mail to Ada', async ({ rabbitmq }) => {
  await rabbitmq.declare('mails');
  await rabbitmq.publish('mails', { to: 'ada@example.com', tries: 0 });
  await expect(rabbitmq.published('mails')).toContainMessage({ to: 'ada@example.com' });
});

test('has sent nothing yet', async ({ rabbitmq }) => {
  await expect(rabbitmq.published('mails')).toBeEmpty();
});
```

Every test gets a virtual host of its own, which is deleted after it. Queues and exchanges with the same name in two tests have nothing to do with each other.

## Where the server is

| `server` | What happens |
|---|---|
| `'rabbitmq:4'` or another image of it | Starts it in a container, with Docker or Podman |
| `'amqp://user:password@host/'` | Uses a server that runs already. It needs the management plugin, and the user has to be an administrator |

A server that EveryTest started is kept for the next run. It ends with `everytest stop`, or with the run if that has `--no-session`. For a server that ran already, `management` is the address of its management plugin if that is not at port 15672. There, EveryTest deletes only the virtual hosts it made.

`await rabbitmq.address()` is the address of the test's virtual host, for your app, and `await rabbitmq.management()` that of the server's management plugin. The password in them shows as `***` in steps, errors and traces.

## Send and see

| | |
|---|---|
| `rabbitmq.declare(queue)` | Makes a durable queue, if your app does not |
| `rabbitmq.publish(queue, message)` | An object is sent as JSON. `{ exchange, key }` in place of the queue sends to an exchange. Fails if no queue takes the message |
| `rabbitmq.published(queue)` | The messages that were sent to a queue by its name |
| `rabbitmq.published(exchange, key)` | The messages that were sent to an exchange, all of them without `key` |
| `rabbitmq.delivered(queue)` | The messages that your app, or anybody else, got from a queue |

`messages()` and `count()` read them. EveryTest gets copies from the server's [tracer](https://www.rabbitmq.com/docs/firehose), so your app still gets every message, and a test also sees those that are long gone from the queue.

## Check

| | |
|---|---|
| `toHaveCount(number)` | There are so many messages |
| `toBeEmpty()` | There is none |
| `toHaveMessages(list)` | The messages are these, in this order |
| `toContainMessage(message)` | One of them is like this, or fits a regular expression |

A message that is an object can have more fields than you name. A check waits until your app has sent the message; the server tells at once, so nothing is asked again and again.
