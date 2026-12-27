import { test, expect } from '@playwright/test';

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
