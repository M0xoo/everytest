import { expect, test } from '@playwright/test';
test('browser-cdp', async ({ browser }) => {
  const s = await browser.newBrowserCDPSession();
  const v = await s.send('Browser.getVersion');
  expect(v.product).toContain('Chrome');
});
