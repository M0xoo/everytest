import { expect, test } from '@playwright/test';

test.skip('is skipped', () => {});
test('skips itself', () => test.skip(true, 'for a reason'));
test.fixme('is to be fixed', () => {});
test.fail('fails as it should', () => expect(1).not.toBe(1));
test.fail('should fail', () => {});
test('is flaky', ({}, info) => {
  console.log('try', info.retry);
  console.error('to stderr');
  expect(info.retry).toBe(1);
});
test('throws', () => {
  throw new TypeError('something broke: badly');
});
test('takes too long', async () => {
  test.setTimeout(100);
  await new Promise(() => {});
});
test('has steps', async () => {
  await test.step('outer', async () => {
    await test.step('inner', async () => {});
  });
});
test('attaches', async ({}, info) => {
  info.annotations.push({ type: 'issue', description: 'https://example.com/1' });
  await info.attach('note', { body: 'text', contentType: 'text/plain' });
});
test.describe.serial('one after the other', () => {
  test('stops', () => expect('a').toContain('b'));
  test('never runs', () => {});
});
test('fails, then skips itself', ({}, info) => {
  test.skip(info.retry > 0);
  expect(1).toBe(2);
});
