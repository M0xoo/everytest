import { expect, test } from '@playwright/test';
test('typed-arrays', () => {
  const u = new Uint8Array([1, 2, 3]);
  expect(u.length).toBe(3);
  expect(Array.from(u.slice(1))).toEqual([2, 3]);
  expect(new Float64Array(2)[0]).toBe(0);
});
