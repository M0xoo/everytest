import { expect, test } from '@playwright/test';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';

let server: Server;
let site: string;

test.beforeAll(async () => {
  server = createServer((request, response) => {
    if (request.url === '/moved') response.writeHead(302, { location: '/data' }).end();
    else response.setHeader('set-cookie', 'a=1').end('{}');
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  site = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(() => void server.close());

test('what a page has read is told before the test goes on', async ({ page }) => {
  const told: string[] = [];
  page.on('response', (response) => told.push(new URL(response.url()).pathname));
  await page.goto(site);
  for (let round = 0; round < 10; round++) {
    told.length = 0;
    await page.evaluate(async () => (await fetch('/moved')).text());
    const now = [...told];
    expect(now, `round ${round}`).toEqual(['/moved', '/data']);
  }
});
