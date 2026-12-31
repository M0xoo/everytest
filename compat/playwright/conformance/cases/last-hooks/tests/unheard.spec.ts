import { test } from '@playwright/test';

test.afterAll(async () => {
  await new Promise(() => {
    setTimeout(() => {
      throw new Error('nobody waits for this');
    }, 10);
  });
});

test('has a last hook in which something else fails', () => {});
