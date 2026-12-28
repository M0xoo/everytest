import { expect, test } from '@playwright/test';
class C {
  static #n = 1;
  static get n() {
    return C.#n;
  }
  _v = 0;
  get v() {
    return this._v;
  }
  set v(x) {
    this._v = x * 2;
  }
}
test('accessors', () => {
  const c = new C();
  c.v = 2;
  expect(c.v).toBe(4);
  expect(C.n).toBe(1);
  const o = {
    _a: 1,
    get a() {
      return this._a;
    },
    set a(x) {
      this._a = x;
    },
  };
  o.a = 5;
  expect(o.a).toBe(5);
});
