import { test } from '@playwright/test';

test.beforeAll(() => {});

for (let number = 1; number <= 9; number++) test(`shares hooks ${number}`, () => {});
