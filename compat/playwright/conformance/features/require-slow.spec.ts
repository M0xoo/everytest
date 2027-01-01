import { expect, test } from '@playwright/test';
test.describe.configure({ mode: 'parallel', retries: 1 });
test('require-slow', async ({}, info) => {
  expect(info.retry).toBeLessThan(2);
  expect(info.project.name).toBeDefined();
});
