import { randomUUID } from 'node:crypto';
import { connect, type ChannelModel, type ConfirmChannel } from 'amqplib';
import { afterAll, beforeAll, inject, test as base } from 'vitest';

const address = inject('address');
let connection: ChannelModel;
beforeAll(async () => void (connection = await connect(address)));
afterAll(() => connection.close());

const test = base.extend<{ channel: ConfirmChannel; queue: string }>({
  channel: async ({}, use) => {
    const channel = await connection.createConfirmChannel();
    await use(channel);
    await channel.close();
  },
  queue: async ({ channel }, use) => {
    const queue = `mails-${randomUUID()}`;
    await channel.assertQueue(queue);
    await use(queue);
    await channel.deleteQueue(queue);
  },
});

for (let i = 0; i < Number(process.env.TESTS); i++) {
  test.concurrent(`keeps an order, ${i}`, async ({ channel, queue, expect }) => {
    channel.sendToQueue(queue, Buffer.from(`order ${i}`));
    await channel.waitForConfirms();
    const message = await channel.get(queue);
    expect(message && message.content.toString()).toBe(`order ${i}`);
    if (message) channel.nack(message);
  });
}
