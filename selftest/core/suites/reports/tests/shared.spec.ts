import { expect, test } from '@playwright/test';

test('is in both projects', () => {});
test.describe('a group', { tag: '@slow' }, () => {
  test.describe('in a group', () => {
    test('has tags @quick', { tag: '@given' }, () => {});
  });
  test('fails <in> "a" group & more', () => expect(1).toBe(2));
});
