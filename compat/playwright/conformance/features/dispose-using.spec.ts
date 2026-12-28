import { expect, test } from '@playwright/test';
test('dispose-using', () => {
  let gone = 0;
  {
    using r = {
      [Symbol.dispose]() {
        gone++;
      },
    };
  }
  expect(gone).toBe(1);
});
