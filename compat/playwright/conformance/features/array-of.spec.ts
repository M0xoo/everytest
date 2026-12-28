import { expect, test } from '@playwright/test';
test('array-of', () => {
  expect([1, 2]).toEqual(expect.arrayOf(expect.any(Number)));
  expect(['a']).not.toEqual(expect.arrayOf(expect.any(Number)));
});
