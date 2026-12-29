import { test as base, type Browser } from '@playwright/test';

export const wrapped = base.extend<object, { browser: Browser }>({
  browser: [
    async ({ browser }, use) => {
      const original = browser.newPage.bind(browser);
      browser.newPage = async (options) => {
        const page = await original(options);
        await page.addInitScript(() => (window.name = 'wrapped'));
        return page;
      };
      await use(browser);
    },
    { scope: 'worker' },
  ],
});
