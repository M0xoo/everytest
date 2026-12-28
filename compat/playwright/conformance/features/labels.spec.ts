import { expect, test } from '@playwright/test';
test('labels', () => {
  let n = 0;
  outer: for (const a of [1, 2])
    for (const b of [1, 2]) {
      if (b === 2) continue outer;
      if (a === 2) break outer;
      n++;
    }
  expect(n).toBe(1);
});
