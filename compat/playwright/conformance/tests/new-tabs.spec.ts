import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { test, expect } from '@playwright/test';
test.describe.configure({ timeout: 8000 });
// Such a tab has no opener: it belongs to the context all the same.
const server = createServer((request, response) => {
  response.setHeader('content-type', 'text/html');
  response.end(request.url === '/' ? '<a href="/next">Next</a><input>' : '<title>Next page</title>');
});
let address = '';
test.beforeAll(async () => {
  await new Promise<void>((done) => server.listen(0, done));
  address = `http://localhost:${(server.address() as AddressInfo).port}`;
});
test.afterAll(() => void server.close());
test.beforeEach(({ page }) => page.goto(address));
for (const [name, press] of Object.entries({
  'modifier and click': (page) => page.getByRole('link').click({ modifiers: ['ControlOrMeta'] }),
  'shift and click': (page) => page.getByRole('link').click({ modifiers: ['Shift'] }),
  'modifier and Enter': (page) => page.getByRole('link').press('ControlOrMeta+Enter'),
  'shift and Enter': (page) => page.getByRole('link').press('Shift+Enter'),
  'scripted click': (page) => page.evaluate(() => {
    const isMac = navigator.platform.startsWith('Mac');
    document.querySelector('a').dispatchEvent(new MouseEvent('click', { metaKey: isMac, ctrlKey: !isMac, bubbles: true, cancelable: true, view: window }));
  }),
  'scripted shift click': (page) => page.evaluate(() => void document.querySelector('a').dispatchEvent(new MouseEvent('click', { shiftKey: true, bubbles: true, cancelable: true, view: window }))),
  'middle button': (page) => page.getByRole('link').click({ button: 'middle' }),
} as Record<string, (page: import('@playwright/test').Page) => Promise<void>>)) {
  test(name, async ({ page, context }) => {
    const [opened] = await Promise.all([context.waitForEvent('page'), press(page)]);
    await expect(opened).toHaveURL(`${address}/next`);
    await expect(opened).toHaveTitle('Next page');
    expect(await opened.opener()).toBe(null);
    await expect(page).toHaveURL(`${address}/`);
  });
}
