import { expect, test } from '@playwright/test';
test('to-pass', async () => {
  let n = 0;
  await expect(async () => {
    expect(++n).toBe(3);
  }).toPass({ intervals: [1] });
});
