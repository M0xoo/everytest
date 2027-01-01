import { expect, test } from '@playwright/test';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';

// A random port may be one that a closed connection still holds, and then the page does not load.
test('connections take their ports in turn', async ({ page }) => {
  const ports: number[] = [];
  const server = createServer((request, response) => {
    if (request.url === '/data') ports.push(request.socket.remotePort!);
    response.writeHead(200, { 'content-type': 'text/html', connection: 'close' }).end('<p>here</p>');
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  await page.goto(`http://127.0.0.1:${(server.address() as AddressInfo).port}/`);
  await page.evaluate(async () => {
    for (let i = 0; i < 20; i++) await (await fetch('/data', { cache: 'no-store' })).text();
  });
  server.close();
  // Only Chromium on Windows asks for random ports.
  if (process.platform !== 'win32') return expect(ports).toHaveLength(20);
  const near = ports.slice(1).filter((port, i) => port > ports[i] && port - ports[i] < 500);
  expect(near.length, `the ports: ${ports}`).toBeGreaterThan(14);
});
