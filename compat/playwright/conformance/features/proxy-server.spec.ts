import { chromium, expect, test } from '@playwright/test';
import http from 'node:http';

test('goes through a proxy', async ({ browser }) => {
  const asked: string[] = [];
  const server = http.createServer((request, response) => {
    asked.push(request.url!);
    response.setHeader('content-type', 'text/html').end('<b>proxied</b>');
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const context = await browser.newContext({ proxy: { server: `127.0.0.1:${(server.address() as any).port}` } });
  const page = await context.newPage();
  await page.goto('http://far.test/x');
  await expect(page.locator('b')).toHaveText('proxied');
  expect(asked).toContain('http://far.test/x');
  await context.close();
  server.close();
});

test.describe('that asks who is there', () => {
  let server: http.Server;
  let asked: string[] = [];
  const inside = http.createServer((request, response) => {
    asked.push(`http://${request.headers.host}${request.url}`);
    response.end('<b>known</b>');
  });
  test.beforeAll(async () => {
    server = http.createServer((request, response) => {
      const known = request.headers['proxy-authorization'];
      if (known !== `Basic ${Buffer.from('ada:secret').toString('base64')}`) {
        return response.writeHead(407, { 'proxy-authenticate': 'Basic realm="x"' }).end();
      }
      asked.push(request.url!);
      response.setHeader('content-type', 'text/html').end('<b>known</b>');
    });
    // A tunnel may be asked for as well.
    server.on('connect', (request, socket) => {
      if (!request.headers['proxy-authorization']) return socket.end('HTTP/1.1 407 No\r\n\r\n');
      socket.write('HTTP/1.1 200 OK\r\n\r\n');
      inside.emit('connection', socket);
    });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  });
  test.afterAll(() => { server.close(); });

  test('signs in, for pages and requests', async ({ browser }) => {
    const { port } = server.address() as any;
    const proxy = { server: `http://127.0.0.1:${port}`, username: 'ada', password: 'secret', bypass: 'direct.test' };
    const context = await browser.newContext({ proxy });
    const page = await context.newPage();
    await page.goto('http://far.test/page');
    await expect(page.locator('b')).toHaveText('known');
    expect(await (await context.request.get('http://far.test/api')).text()).toBe('<b>known</b>');
    expect(asked).toEqual(expect.arrayContaining(['http://far.test/page', 'http://far.test/api']));
    await expect(page.goto('http://direct.test/')).rejects.toThrow('ERR_NAME_NOT_RESOLVED');
    await context.close();
  });

  test('also for a browser as a whole', async () => {
    const { port } = server.address() as any;
    const own = await chromium.launch({ proxy: { server: `127.0.0.1:${port}`, username: 'ada', password: 'secret' } });
    const page = await own.newPage();
    await page.goto('http://whole.test/');
    await expect(page.locator('b')).toHaveText('known');
    await own.close();
  });
});
