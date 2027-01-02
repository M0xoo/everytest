import { expect, test } from '@playwright/test';

test.describe('after all', () => {
  test.afterAll(({}, given) => {
    const info = test.info();
    expect([info.title, info.status, info.retry]).toEqual(['second', 'passed', 0]);
    expect(given.title).toBe('second');
    expect(info.outputPath('a.txt')).toContain('second');
  });
  test('first', () => {});
  test('second', () => {});
});

test('a test after it has its own', () => {
  expect(test.info().title).toBe('a test after it has its own');
});
