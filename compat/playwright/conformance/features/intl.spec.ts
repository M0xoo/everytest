import { expect, test } from '@playwright/test';
test('intl', () => {
  expect(new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' }).format(1234.5)).toBe('$1,234.50');
  expect((1234.5).toLocaleString('en-US')).toBe('1,234.5');
});
