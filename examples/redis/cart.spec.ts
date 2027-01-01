import { test, expect } from 'everytest';

test('begins empty', async ({ redis }) => {
  await expect(redis.keys('*')).toHaveCount(0);
  await expect(redis.key('cart:1')).not.toExist();
});

test('puts values in and reads them', async ({ redis }) => {
  await redis.set('greeting', 'hello');
  await redis.set('cart:1', { items: 2, about: { gift: true } });
  await redis.set('jobs', [{ mail: 'ada@example.com' }, 'clean up']);
  await expect(redis.key('greeting')).toHaveValue(/^hel/);
  await expect(redis.key('cart:1')).toHaveValue({ items: 2, about: { gift: true } });
  await expect(redis.key('cart:1')).toContain({ items: 2 });
  await expect(redis.key('jobs')).toContain({ mail: 'ada@example.com' });
  await expect(redis.key('jobs')).toHaveCount(2);
  await expect(redis.keys('*')).toHaveValue(['cart:1', 'greeting', 'jobs']);
  expect(await redis.key('cart:1').value()).toEqual({ items: '2', about: '{"gift":true}' });
});

test('runs any command', async ({ redis }) => {
  expect(await redis.run('INCRBY', 'visits', 3)).toBe(3);
  await redis.run('ZADD', 'scores', 7, 'ada', 5, 'bob');
  await expect(redis.key('scores')).toHaveValue({ ada: 7, bob: 5 });
  await redis.run('SADD', 'online', 'bob', 'ada');
  await expect(redis.key('online')).toHaveValue(['ada', 'bob']);
  await redis.run('XADD', 'events', '1-1', 'kind', 'paid');
  await expect(redis.key('events')).toContain({ kind: 'paid' });
  await expect(redis.run('INCR', 'scores')).rejects.toThrow('WRONGTYPE');
});

test('waits for what a program writes', async ({ redis, terminal }) => {
  const env = { URL: await redis.address() };
  await terminal.run('sleep 0.3; redis-cli --no-auth-warning -u "$URL" RPUSH jobs \'{"mail":"bob@example.com","tries":0}\'', { env });
  await expect(redis.key('jobs')).toContain({ mail: 'bob@example.com' });
  await expect(terminal).toHaveExitCode(0);
});
