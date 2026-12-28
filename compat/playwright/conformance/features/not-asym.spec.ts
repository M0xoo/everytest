import { expect, test } from '@playwright/test';
test('not-asym', () => {
  expect({ a: 1 }).toEqual(expect.not.objectContaining({ b: 1 }));
  expect(['a']).toEqual(expect.not.arrayContaining(['b']));
  expect('abc').toEqual(expect.not.stringContaining('x'));
});
