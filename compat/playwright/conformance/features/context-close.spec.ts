import { expect, test } from '@playwright/test';
test('context-close', async ({ browser }) => {
  const c = await browser.newContext();
  let closed = 0;
  c.on('close', () => closed++);
  await c.close();
  expect(closed).toBe(1);
});
