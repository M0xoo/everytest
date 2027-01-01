import { test } from '@playwright/test';

for (let number = 1; number <= 5; number++) test.skip(`left out ${number}`, () => {});

test.describe.fixme('later', () => {
  test('not yet', () => {});
});

for (let number = 1; number <= 4; number++) test(`runs ${number}`, () => {});
