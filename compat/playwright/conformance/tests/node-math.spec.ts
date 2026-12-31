import { test, expect } from '@playwright/test';
import { price } from './support/price';

test('counts with what lives in Node', () => {
  expect([Math.round(price), Math.max(price, 2), Math.pow(price, 2)]).toEqual([6, 5.5, 30.25]);
  expect([parseInt(price, 10), parseFloat(price)]).toEqual([5, 5.5]);
  expect(new Date(2026, price).getMonth()).toBe(5);
});
