import { test, expect } from '@playwright/test';

const order: string[] = [];

test.describe.serial('recovers as a whole', () => {
  let steps = 0;
  test('one', () => { steps++; });
  test('two', async ({}, info) => { expect(steps).toBe(1); expect(info.retry).toBe(1); });
  test('three', () => expect(steps).toBe(1));
});

test.describe.serial('stops at a failure', () => {
  test('before', () => {});
  test('fails: here', () => expect(true).toBe(false));
  test('never runs', () => {});
});

test.describe('a block in the middle of a file', () => {
  test('runs before it', () => void order.push('before'));
  test.describe.serial('block', () => {
    test('begins', () => void order.push('begins'));
    test('ends', () => void order.push('ends'));
  });
  test('runs after it', () => expect(order).toEqual(['before', 'begins', 'ends']));
});
