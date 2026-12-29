import { expect, test } from '@playwright/test';

test('arrays of a length', () => {
  expect(Array(3).fill('a')).toEqual(['a', 'a', 'a']);
  expect(new Array(2).fill(0).map((_, index) => index)).toEqual([0, 1]);
  expect(Array(4).join('-')).toBe('---');
  expect(Array('a', 'b')).toEqual(['a', 'b']);
  expect(Array('3')).toEqual(['3']);
  expect(() => Array(-1)).toThrow('Invalid array length');
});
