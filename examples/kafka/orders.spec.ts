import { test, expect } from 'everytest';

test('begins empty', async ({ kafka }) => {
  await expect(kafka.topic('orders')).toBeEmpty();
});

test('sends messages and sees them', async ({ kafka }) => {
  await kafka.createTopic('orders', 3);
  await kafka.send('orders', { id: 1, state: 'paid' }, { key: 'ada' });
  await kafka.send('orders', 'clean up', { partition: 2 });
  await expect(kafka.topic('orders')).toHaveCount(2);
  await expect(kafka.topic('orders')).toContainMessage(/^clean/);
  await expect(kafka.topic('orders', 'ada')).toHaveMessages([{ state: 'paid' }]);
  expect(await kafka.topic('orders', 'ada').messages()).toEqual([{ id: 1, state: 'paid' }]);
});

test('says when a topic is there already', async ({ kafka }) => {
  await kafka.createTopic('orders');
  await expect(kafka.createTopic('orders')).rejects.toThrow('already exists');
});

test('waits for what a program sends', async ({ kafka, terminal }) => {
  const env = { BROKER: await kafka.address() };
  await terminal.run(`sleep 0.3; echo 'bob:{"id":2}' | kcat -P -b "$BROKER" -t orders -K :`, { env });
  await expect(kafka.topic('orders', 'bob')).toContainMessage({ id: 2 });
  await expect(terminal).toHaveExitCode(0);
});
