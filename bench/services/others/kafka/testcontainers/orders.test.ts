import { randomUUID } from 'node:crypto';
import { Kafka, logLevel } from 'kafkajs';
import { afterAll, beforeAll, inject, test as base } from 'vitest';

const address = inject('address');
const kafka = new Kafka({ brokers: [address], logLevel: logLevel.NOTHING, retry: { initialRetryTime: 20, retries: 10 } });
const admin = kafka.admin();
const producer = kafka.producer();
beforeAll(async () => {
  await admin.connect();
  await producer.connect();
});
afterAll(async () => {
  await producer.disconnect();
  await admin.disconnect();
});

const test = base.extend<{ topic: string }>({
  topic: async ({}, use) => {
    const topic = `orders-${randomUUID()}`;
    await admin.createTopics({ topics: [{ topic, numPartitions: 1 }] }).catch((error) => {
      // It is made, but not every part of the broker knows it yet. The producer asks again, soon.
      if (error.type !== 'UNKNOWN_TOPIC_OR_PARTITION') throw error;
    });
    await use(topic);
    await admin.deleteTopics({ topics: [topic] });
  },
});

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test.concurrent(`keeps an order, ${i}`, async ({ topic, expect }) => {
    await producer.send({ topic, messages: [{ value: `order ${i}` }] });
    const consumer = kafka.consumer({ groupId: topic });
    await consumer.connect();
    await consumer.subscribe({ topic, fromBeginning: true });
    const value = await new Promise<string>((resolve) => {
      void consumer.run({ eachMessage: async ({ message }) => resolve(String(message.value)) });
    });
    await consumer.disconnect();
    expect(value).toBe(`order ${i}`);
  });
}
