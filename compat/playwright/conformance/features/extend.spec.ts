import { expect, test } from '@playwright/test';
const more = expect.extend({
  toBeEven(value: number) {
    const pass = value % 2 === 0;
    return { pass, message: () => `${value} is not even` };
  },
});
test('extend', () => {
  more(2).toBeEven();
  more(3).not.toBeEven();
  expect(() => more(3).toBeEven()).toThrow('3 is not even');
});
