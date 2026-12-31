import { expect, test } from '@playwright/test';

test('waits until a value is another one', async () => {
  let asked = 0;
  await expect.poll(() => ++asked).not.toBe(1);
  expect(asked).toBe(2);
  await expect(expect.poll(() => 1, { timeout: 100 }).not.toBe(1)).rejects.toThrow();
});
