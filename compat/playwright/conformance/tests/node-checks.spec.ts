import { test, expect } from '@playwright/test';
import { amount } from './support/price';

// In a file of its own: whatever else counts with the amount would leave the file to Node before.
test('asks whether what lives in Node is a number', () => {
  expect([isNaN(amount), isFinite(amount)]).toEqual([false, true]);
});
