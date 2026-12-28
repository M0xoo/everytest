import { test } from '@playwright/test';

test.describe('a group', () => {
  for (const name of ['one', 'two', 'three']) test(`${name} @quick`, () => {});
});
test.describe('in order', () => {
  test.describe.configure({ mode: 'serial' });
  test('begins', () => {});
  test('ends', () => {});
});
