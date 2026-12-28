import { expect, test } from '@playwright/test';
test('match-all', () => {
  const all = [...'a1b2'.matchAll(/(?<l>[a-z])(\d)/g)];
  expect(all.map((m) => m.groups!.l + m[2])).toEqual(['a1', 'b2']);
});
