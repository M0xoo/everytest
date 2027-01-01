import { expect, test } from '@playwright/test';
function* count() {
  yield 1;
  yield 2;
}
test('generator', () => {
  expect([...count()]).toEqual([1, 2]);
  const g = count();
  expect(g.next()).toEqual({ value: 1, done: false });
});
