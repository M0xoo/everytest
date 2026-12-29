import { expect, test, type Request } from '@playwright/test';
import http from 'node:http';

let server: http.Server;
let site = '';

test.beforeAll(async () => {
  server = http.createServer((request, response) => {
    response.setHeader('x-path', request.url!);
    response.setHeader('set-cookie', 'hidden=1; HttpOnly; Path=/');
    if (request.url === '/one') return response.writeHead(302, { location: '/two' }).end();
    response.setHeader('content-type', 'text/html').end('<p>here</p>');
  });
  await new Promise<void>((done) => server.listen(0, done));
  site = `http://localhost:${(server.address() as any).port}`;
});
test.afterAll(() => {
  server.close();
});

// The browser tells them apart from the request itself, often late when there are many.
test('every request that is over has all its headers, and those of a redirect are its own', async ({ page }) => {
  const over: Request[] = [];
  const told: Promise<unknown>[] = [];
  page.on('requestfinished', (request) => {
    over.push(request);
    told.push(
      (async () => {
        const response = (await request.response())!;
        const [sent, received] = [await request.allHeaders(), await response.allHeaders()];
        return [new URL(request.url()).pathname, received['x-path'], received['set-cookie'], sent.host];
      })(),
    );
  });
  await page.goto(`${site}/one`);
  await page.evaluate(async () => {
    const paths = Array.from({ length: 60 }, (_, at) => (at % 3 ? `/${at}` : '/one'));
    await Promise.all(paths.map(async (path) => (await fetch(path, { cache: 'no-store' })).text()));
  });
  await expect.poll(() => over.length).toBe(82);
  for (const [asked, path, cookie, host] of (await Promise.all(told)) as string[][])
    expect([path, cookie, host]).toEqual([asked, 'hidden=1; HttpOnly; Path=/', new URL(site).host]);
});
