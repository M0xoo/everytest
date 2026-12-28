import { expect, test } from '@playwright/test';
test('structured', () => {
  const a = { d: new Date(5), m: new Map([[1, { b: 2 }]]) };
  const c = structuredClone(a);
  expect(c).toEqual(a);
  expect(c.m).not.toBe(a.m);
});
