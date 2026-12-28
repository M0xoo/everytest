import { expect, test } from '@playwright/test';
test('tagged', () => {
  const t = (s: TemplateStringsArray, ...v: any[]) => s.raw.join('|') + v.join(',');
  expect(t`a${1}b${2}c`).toBe('a|b|c1,2');
});
