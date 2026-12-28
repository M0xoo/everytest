import { expect, test } from '@playwright/test';
const s = Symbol('s');
test('symbol', () => {
  const o = { [s]: 1, a: 2 };
  expect(o[s]).toBe(1);
  expect(Object.keys(o)).toEqual(['a']);
  expect(s.toString()).toBe('Symbol(s)');
});
