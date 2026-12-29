import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

let server: http.Server;
let site = '';
let asked: string[] = [];

test.beforeAll(async () => {
  server = http.createServer((request, response) => {
    asked.push(`${request.method} ${request.url}`);
    let body = '';
    request.on('data', (part) => (body += part));
    request.on('end', () => {
      if (request.url === '/moved') return response.writeHead(302, { location: '/data?b=2' }).end();
      if (request.url === '/slow') {
        response.setHeader('content-type', 'text/plain').write('one ');
        return setTimeout(() => response.end('two'), 300);
      }
      if (request.url === '/picture')
        return response.setHeader('content-type', 'image/png').end(Buffer.from([1, 2, 200]));
      if (request.url === '/') {
        response.setHeader('set-cookie', ['a=1; Path=/; HttpOnly', 'b=2; Secure; SameSite=Lax']);
        return response.setHeader('content-type', 'text/html').end('<title>Shop</title><p>hello</p>');
      }
      response.setHeader('content-type', 'application/json').end(JSON.stringify({ url: request.url, body }));
    });
  });
  await new Promise<void>((done) => server.listen(0, done));
  site = `http://localhost:${(server.address() as any).port}`;
});
test.afterAll(() => {
  server.close();
});
test.beforeEach(() => {
  asked = [];
});

const visit = (page: any) =>
  page.evaluate(async () => {
    const text = async (url: string, options?: RequestInit) => (await fetch(url, options)).text();
    const picture = [...new Uint8Array(await (await fetch('/picture')).arrayBuffer())];
    return [
      await text('/data?a=1'),
      await text('/data', { method: 'POST', body: 'one' }),
      await text('/data', { method: 'POST', body: 'two' }),
      await text('/moved'),
      picture,
    ];
  });

for (const ending of ['har', 'zip']) {
  test(`records and plays back a ${ending}`, async ({ browser }, info) => {
    const file = info.outputPath(`all.${ending}`);
    const first = await browser.newContext({ recordHar: { path: file } });
    const page = await first.newPage();
    await page.goto(`${site}/`);
    const seen = await visit(page);
    await first.close();
    expect(asked.length).toBe(7);

    if (ending === 'har') {
      const { log } = JSON.parse(fs.readFileSync(file, 'utf8'));
      expect(log.version).toBe('1.2');
      expect(log.pages.map((one: any) => one.title)).toEqual(['Shop']);
      expect(log.pages[0].pageTimings.onLoad).toBeGreaterThan(0);
      const short = log.entries.map(({ request, response }: any) => [
        request.method,
        new URL(request.url).pathname,
        response.status,
        response.content.mimeType,
        response.redirectURL,
      ]);
      expect(short).toEqual([
        ['GET', '/', 200, 'text/html', ''],
        ['GET', '/picture', 200, 'image/png', ''],
        ['GET', '/data', 200, 'application/json', ''],
        ['POST', '/data', 200, 'application/json', ''],
        ['POST', '/data', 200, 'application/json', ''],
        ['GET', '/moved', 302, 'x-unknown', `${site}/data?b=2`],
        ['GET', '/data', 200, 'application/json', ''],
      ]);
      const [main, picture, data, post] = log.entries;
      expect(main.response.content.text).toContain('hello');
      expect(main.response.cookies).toEqual([
        expect.objectContaining({ name: 'a', value: '1', httpOnly: true }),
        expect.objectContaining({ name: 'b', value: '2', secure: true, sameSite: 'Lax' }),
      ]);
      expect(main.request.headers.some(({ name }: any) => name.toLowerCase() === 'user-agent')).toBe(true);
      expect(main.response.httpVersion).toBe('HTTP/1.1');
      expect(main.serverIPAddress).toBeTruthy();
      expect(picture.response.content).toMatchObject({
        size: 3,
        mimeType: 'image/png',
        encoding: 'base64',
        text: 'AQLI',
      });
      expect(data.request.queryString).toEqual([{ name: 'a', value: '1' }]);
      expect(post.request.postData.text).toBe('one');
      for (const { timings, time, startedDateTime } of log.entries) {
        expect(time).toBeGreaterThanOrEqual(0);
        expect(timings.wait).toBeGreaterThanOrEqual(-1);
        expect(Math.abs(Date.parse(startedDateTime) - Date.now())).toBeLessThan(60000);
      }
    }

    asked = [];
    const second = await browser.newContext();
    await second.routeFromHAR(file);
    const again = await second.newPage();
    await again.goto(`${site}/`);
    await expect(again.locator('p')).toHaveText('hello');
    expect(await visit(again)).toEqual(seen);
    expect(asked).toEqual([]);
    expect(
      await again.evaluate(() =>
        fetch('/other').then(
          () => 'there',
          () => 'refused',
        ),
      ),
    ).toBe('refused');
  });
}

test('updates an archive for some addresses, and falls back for others', async ({ page, context }, info) => {
  const file = info.outputPath('some/some.har');
  await page.routeFromHAR(file, { url: '**/data*', update: true });
  await page.goto(`${site}/`);
  await visit(page);
  await context.close();
  const { log } = JSON.parse(fs.readFileSync(file, 'utf8'));
  expect(log.entries.map(({ request }: any) => new URL(request.url).pathname)).toEqual([
    '/data',
    '/data',
    '/data',
    '/data',
  ]);
  expect(log.entries[0].request.cookies).toEqual([]);
  expect(log.entries[0].response.content._file).toMatch(/^[0-9a-f]{40}\.json$/);
  expect(fs.existsSync(path.join(path.dirname(file), log.entries[0].response.content._file))).toBe(true);
});

test('keeps an answer that ends while the context closes', async ({ browser }, info) => {
  const file = info.outputPath('slow.har');
  const context = await browser.newContext({ recordHar: { path: file } });
  const page = await context.newPage();
  await page.goto(`${site}/`);
  await page.evaluate(async () => {
    (window as any).answer = await fetch('/slow');
  });
  await context.close();
  const { log } = JSON.parse(fs.readFileSync(file, 'utf8'));
  expect(log.entries.at(-1).response.content.text).toBe('one two');
});

test('plays back and asks for the rest', async ({ browser }, info) => {
  const file = info.outputPath('one.har');
  const first = await browser.newContext({ recordHar: { path: file, urlFilter: /a=1/, mode: 'minimal' } });
  const page = await first.newPage();
  await page.goto(`${site}/`);
  await visit(page);
  await first.close();
  asked = [];
  const second = await browser.newContext();
  const again = await second.newPage();
  await again.routeFromHAR(file, { notFound: 'fallback' });
  await again.goto(`${site}/`);
  await visit(again);
  expect(asked).toHaveLength(6);
  expect(asked).not.toContain('GET /data?a=1');
});

test('how long and how much', async ({ page }) => {
  const [response] = await Promise.all([
    page.waitForResponse('**/data'),
    page
      .goto(`${site}/`)
      .then(() =>
        page.evaluate(() => fetch('/data', { method: 'POST', body: '12345' }).then((answer) => answer.text())),
      ),
  ]);
  await response.finished();
  const request = response.request();
  const timing = request.timing();
  expect(Math.abs(timing.startTime - Date.now())).toBeLessThan(60000);
  expect(timing.requestStart).toBeGreaterThanOrEqual(0);
  expect(timing.responseStart).toBeGreaterThanOrEqual(timing.requestStart);
  expect(timing.responseEnd).toBeGreaterThanOrEqual(timing.responseStart);
  const sizes = await request.sizes();
  expect(sizes.requestBodySize).toBe(5);
  expect(sizes.responseBodySize).toBe((await response.body()).length);
  expect(sizes.requestHeadersSize).toBeGreaterThan(200);
  expect(sizes.responseHeadersSize).toBeGreaterThan(80);
  expect((await response.serverAddr())!.port).toBe(Number(new URL(site).port));
  expect(await response.securityDetails()).toEqual({});
});
