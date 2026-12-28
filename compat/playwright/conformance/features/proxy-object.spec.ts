import { expect, test } from '@playwright/test';
test('proxy-object', () => {
  const p: any = new Proxy({}, { get: (_, n) => 'got ' + String(n) });
  expect(p.foo).toBe('got foo');
});
