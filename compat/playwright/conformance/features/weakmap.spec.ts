import { expect, test } from '@playwright/test';
test('weakmap', () => {
  const k = {};
  const w = new WeakMap([[k, 1]]);
  expect(w.get(k)).toBe(1);
  expect(new WeakSet([k]).has(k)).toBe(true);
});
