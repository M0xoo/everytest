import { expect, test } from '@playwright/test';
class C {
  *[Symbol.iterator]() {
    yield 1;
    yield 2;
  }
}
test('iterator', () => {
  expect([...new C()]).toEqual([1, 2]);
});
