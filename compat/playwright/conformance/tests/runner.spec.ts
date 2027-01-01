import { test as base, expect } from '@playwright/test';

const order: string[] = [];
const test = base.extend<{ greeting: string; name: string; auto: void }, { shared: { uses: number } }>({
  name: ['world', { option: true }],
  greeting: async ({ name }, use) => {
    order.push('setup');
    await use(`hello ${name}`);
    order.push('teardown');
  },
  auto: [async ({}, use) => { order.push('auto'); await use(); }, { auto: true }],
  shared: [async ({}, use) => use({ uses: 0 }), { scope: 'worker' }],
});

test('sets fixtures up on demand', async ({ greeting, shared }) => {
  shared.uses++;
  expect(greeting).toBe('hello world');
  expect(order).toEqual(['auto', 'setup']);
});

test('tears fixtures down after each test', async ({ shared }) => {
  expect(++shared.uses).toBe(2);
  expect(order).toEqual(['auto', 'setup', 'teardown', 'auto']);
});

test.describe('options', () => {
  test.use({ name: 'there' });
  test('override', ({ greeting }) => expect(greeting).toBe('hello there'));
});

test.describe('hooks', () => {
  const calls: string[] = [];
  test.beforeAll(() => { calls.push('all'); });
  test.beforeEach(() => { calls.push('each'); });
  test.afterEach(() => { calls.push('after'); });
  test('first', () => expect(calls).toEqual(['all', 'each']));
  test('second', () => expect(calls).toEqual(['all', 'each', 'after', 'each']));
});

test('sees the environment of global setup', () => expect(process.env.FROM_GLOBAL_SETUP).toBe('yes'));

test('gets a parallel index below the worker count', async ({}, info) => {
  expect(info.parallelIndex).toBeLessThan(3);
  expect(process.env.TEST_PARALLEL_INDEX).toBe(String(info.parallelIndex));
});

test('is flaky', async ({}, info) => expect(info.retry).toBe(1));

test('runs in a new process after a failure', ({ shared }) => expect(shared.uses).toBe(0));

test.skip('is skipped', () => { throw new Error('ran'); });
test.fixme('is broken', () => { throw new Error('ran'); });
test('skips itself', () => { test.skip(true, 'not here'); throw new Error('ran'); });
test('is expected to fail', () => { test.fail(); expect(1).toBe(2); });
test('fails: expected to fail but passes', () => { test.fail(); });

test.describe('after a skip', () => {
  let seen: unknown[] = [];
  test.afterEach(({}, info) => { seen = [info.status, info.expectedStatus]; });
  test('skips itself on its way', () => test.skip(true, 'not here'));
  test('a skipped test was expected to be skipped', () => expect(seen).toEqual(['skipped', 'skipped']));
});

test('returns values from steps', async () => {
  expect(await test.step('outer', () => test.step('inner', async () => 42))).toBe(42);
});

test('fails: soft assertions', () => {
  expect.soft(1).toBe(2);
  expect.soft('a').toBe('b');
});

test('polls', async () => {
  let tries = 0;
  await expect.poll(() => ++tries).toBeGreaterThan(2);
  await expect(async () => expect(++tries).toBeGreaterThan(5)).toPass();
});
