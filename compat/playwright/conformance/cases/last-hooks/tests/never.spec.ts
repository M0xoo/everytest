import { test } from '@playwright/test';

test.afterAll(async () => {
  await new Promise(() => {});
});

test('has a last hook that never ends', () => {});
