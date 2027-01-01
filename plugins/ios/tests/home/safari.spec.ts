import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { test, expect } from 'everytest';

const server = createServer((request, response) => {
  const title = request.url === '/basket' ? 'Basket' : 'Shop';
  response.setHeader('content-type', 'text/html');
  response.end(`<meta name="viewport" content="width=device-width"><h1>${title}</h1>
    <a href="/basket" style="position: fixed; bottom: 150px; right: 40px">To the basket</a>`);
});

test.beforeAll(() => new Promise<void>((resolve) => server.listen(0, resolve)));
test.afterAll(() => void server.close());

// Where the link is, the Safari of a new simulator shows its tip "View Bookmarks, Share Menu, and Open Tabs".
test('nothing covers a page in Safari', async ({ ios }) => {
  await ios.openUrl(`http://localhost:${(server.address() as AddressInfo).port}/`);
  // The first page after a boot takes longer than 12 s on a Mac of GitHub.
  await expect(ios.getByRole('heading', { name: 'Shop' })).toBeVisible({ timeout: 60_000 });
  await ios.getByRole('link', { name: 'To the basket' }).first().tap();
  await expect(ios.getByRole('heading', { name: 'Basket' })).toBeVisible();
});
