import { expect, test } from '@playwright/test';
test('formdata', async () => {
  const f = new FormData();
  f.append('a', '1');
  expect(f.get('a')).toBe('1');
});
