import { expect, test } from '@playwright/test';
test('bigint', () => {
  expect(2n ** 64n).toBe(18446744073709551616n);
  expect(BigInt(5) + 1n).toBe(6n);
});
