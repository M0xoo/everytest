import { expect, test } from '@playwright/test';
import { mergeExpects } from '@playwright/test';
const a = expect.extend({
  toBeA(v: any) {
    return { pass: v === 'a', message: () => 'no' };
  },
});
const b = expect.extend({
  toBeB(v: any) {
    return { pass: v === 'b', message: () => 'no' };
  },
});
test('merge-expects', () => {
  const m = mergeExpects(a, b);
  m('a').toBeA();
  m('b').toBeB();
});
