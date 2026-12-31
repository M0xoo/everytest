import { test, expect } from 'everytest';

test('begins empty', async ({ rabbitmq }) => {
  await expect(rabbitmq.published('mails')).toBeEmpty();
});

test('sends messages and sees them', async ({ rabbitmq }) => {
  await rabbitmq.declare('mails');
  await rabbitmq.publish('mails', { to: 'ada@example.com', tries: 0 });
  await rabbitmq.publish('mails', 'clean up');
  await expect(rabbitmq.published('mails')).toHaveMessages([{ to: 'ada@example.com' }, 'clean up']);
  await expect(rabbitmq.published('mails')).toContainMessage(/^clean/);
  await expect(rabbitmq.delivered('mails')).toBeEmpty();
  expect(await rabbitmq.published('mails').messages()).toEqual([{ to: 'ada@example.com', tries: 0 }, 'clean up']);
});

test('says when no queue takes a message', async ({ rabbitmq }) => {
  await expect(rabbitmq.publish('nowhere', 'hello')).rejects.toThrow('there is no queue "nowhere"');
});

test('waits for what a program sends and gets', async ({ rabbitmq, terminal }) => {
  await rabbitmq.declare('mails');
  const env = { URL: await rabbitmq.address() };
  await terminal.run(`sleep 0.3; amqp-publish -u "$URL" -r mails -b '{"to":"bob@example.com"}'; amqp-get -u "$URL" -q mails`, { env });
  await expect(rabbitmq.published('mails')).toContainMessage({ to: 'bob@example.com' });
  await expect(rabbitmq.delivered('mails')).toHaveCount(1);
  await expect(terminal).toHaveExitCode(0);
});
