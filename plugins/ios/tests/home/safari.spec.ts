import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';
import { test, expect } from 'everytest';

const server = createServer((request, response) => {
  if (request.url === '/late.css') {
    setTimeout(() => response.setHeader('content-type', 'text/css').end('h1 { color: green }'), 3000);
    return;
  }
  const title = request.url === '/basket' ? 'Basket' : request.url === '/till' ? 'Till' : 'Shop';
  const late = request.url === '/late' || request.url === '/till' ? '<link rel="stylesheet" href="/late.css"><p>Below</p>' : '';
  response.setHeader('content-type', 'text/html');
  response.setHeader('cache-control', 'no-store');
  response.end(`<meta name="viewport" content="width=device-width"><h1>${title}</h1>
    <a href="/basket" style="position: fixed; bottom: 150px; right: 40px">To the basket</a>
    <a href="/till" style="position: fixed; bottom: 250px; right: 40px">To the till</a>${late}`);
});
const address = () => `http://localhost:${(server.address() as AddressInfo).port}`;

test.beforeAll(() => new Promise<void>((resolve) => server.listen(0, resolve)));
test.afterAll(() => void server.close());

// Where the link is, the Safari of a new simulator shows its tip "View Bookmarks, Share Menu, and Open Tabs".
test('nothing covers a page in Safari', async ({ ios }) => {
  await ios.openUrl(address());
  // The first page after a boot takes longer than 12 s on a Mac of GitHub.
  await expect(ios.getByRole('heading', { name: 'Shop' })).toBeVisible({ timeout: 60_000 });
  await ios.getByRole('link', { name: 'To the basket' }).first().tap();
  await expect(ios.getByRole('heading', { name: 'Basket' })).toBeVisible();
});

// Safari tells what is on a page before it lays it out, and a finger does nothing until then.
test('no tap on a page that is not laid out yet is lost', async ({ ios }) => {
  await ios.openUrl(`${address()}/late`);
  await expect(ios.getByRole('heading', { name: 'Shop' })).toBeVisible({ timeout: 60_000 });
  await ios.getByRole('link', { name: 'To the till' }).first().tap();
  await expect(ios.getByRole('heading', { name: 'Till' })).toBeVisible();
  // The page before is still on the screen.
  await ios.getByRole('link', { name: 'To the basket' }).first().tap();
  await expect(ios.getByRole('heading', { name: 'Basket' })).toBeVisible();
});
