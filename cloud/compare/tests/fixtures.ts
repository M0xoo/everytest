/* eslint-disable notice/notice */

import { test as baseTest } from '@playwright/test';

export { expect } from '@playwright/test';

export const test = baseTest.extend({
  page: async ({ page }, use) => {
    await page.goto('http://127.0.0.1:4199');
    await use(page);
  },
});
