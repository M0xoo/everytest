import { test } from '@playwright/test';

test('by itself', () => {});

test.describe('one after the other', () => {
  test.describe.configure({ mode: 'serial' });
  for (let number = 1; number <= 3; number++) test(`in order ${number}`, () => {});
});

test.describe('with hooks', () => {
  test.afterAll(() => {});
  for (let number = 1; number <= 5; number++) test(`hooked ${number}`, () => {});
});

test('at the end', () => {});
