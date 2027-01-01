---
title: Kafka
description: Send messages through Kafka, and wait until your app has sent one.
short: Kafka
---

## A test

Name an image to start brokers from:

```ts everytest.config.ts
import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 60_000,
  use: { kafkaOptions: { server: 'apache/kafka-native:4.4.0' } },
});
```

```ts tests/orders.spec.ts
import { test, expect } from 'everytest';

test('says that order 1 is paid', async ({ kafka }) => {
  await kafka.send('orders', { id: 1, state: 'paid' }, { key: 'ada' });
  await expect(kafka.topic('orders', 'ada')).toContainMessage({ state: 'paid' });
});

test('has sent nothing yet', async ({ kafka }) => {
  await expect(kafka.topic('orders')).toBeEmpty();
});
```

Every test gets a broker without topics. Nobody else uses it until the test has ended, so your app can keep the names of its topics and groups.

## Where the broker is

| | |
|---|---|
| `server: 'apache/kafka-native:4.4.0'` | Starts brokers from this image, or from `apache/kafka`, with Docker or Podman |
| `url: 'localhost:9092'` | Uses a broker that runs already, without TLS and without a password |

EveryTest starts one broker for each test that runs at the same time. After a test it deletes the topics, and the next test takes the broker. Brokers are kept for the next run. They end with `everytest stop`, or with the run if that has `--no-session`.

At a `url`, one test at a time runs, and it sees only messages that were sent after it began. EveryTest deletes nothing there.

`await kafka.address()` is the address of the test's broker, for your app.

## Send and see

| | |
|---|---|
| `kafka.createTopic(name, partitions)` | Makes a topic, with one partition if you do not say how many |
| `kafka.send(topic, message)` | An object is sent as JSON. If there is no such topic, it is made |
| `kafka.send(topic, message, { key, partition })` | With a key, or to another partition than number 0 |
| `kafka.topic(name)` | The messages of a topic |
| `kafka.topic(name, key)` | Only those with this key |

`messages()` and `count()` read them. EveryTest is in no group, so your app still gets every message. Kafka keeps the order only within a partition, and so does `messages()`.

## Check

| | |
|---|---|
| `toHaveCount(number)` | There are so many messages |
| `toBeEmpty()` | There is none |
| `toHaveMessages(list)` | The messages are these, in this order |
| `toContainMessage(message)` | One of them is like this, or fits a regular expression |

A message that is an object can have more fields than you name. A check waits until your app has sent the message; the broker answers as soon as there is one.
