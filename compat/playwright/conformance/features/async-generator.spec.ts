import { expect, test } from '@playwright/test';
async function* count() {
  yield 1;
  yield 2;
}
test('async-generator', async () => {
  const all = [];
  for await (const n of count()) all.push(n);
  expect(all).toEqual([1, 2]);
});
