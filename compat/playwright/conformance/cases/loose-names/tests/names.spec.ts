import { expect, test } from '@playwright/test';
// @ts-ignore
import { missing, one, two as second } from 'shown-late';

test('a package shows its names only when it runs', () => {
  expect([one(), second()]).toEqual(['one', 'two']);
});

test('a name that a package does not have is undefined', () => {
  expect(missing).toBeUndefined();
});
