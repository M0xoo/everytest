import { expect, test } from '@playwright/test';
import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';

let server: Server;
let site: string;
const heard = new Map<string, string | undefined>();
const agents = new Map<string, string | undefined>();

test.beforeAll(async () => {
  server = createServer((request, response) => {
    heard.set(request.url!, request.headers['accept-language']);
    agents.set(request.url!, request.headers['user-agent']);
    const isScript = request.url === '/worker.js';
    response.setHeader('content-type', isScript ? 'text/javascript' : 'text/html');
    response.end(isScript ? "fetch('/from-worker').then(() => postMessage(navigator.language))" : '<p>here</p>');
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  site = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});
test.afterAll(() => {
  server.close();
});
test.beforeEach(() => heard.clear());

const inWorker = () => new Promise((done) => (new Worker('/worker.js').onmessage = ({ data }) => done(data)));

test('the language is English if nothing else is asked for', async ({ page, browser, request }) => {
  await page.goto(`${site}/page`);
  await page.evaluate(() => fetch('/fetch').then((response) => response.text()));
  expect(await page.evaluate(inWorker)).toBe('en-US');
  expect(await page.evaluate(() => [navigator.language, new Intl.NumberFormat().resolvedOptions().locale])).toEqual(['en-US', 'en-US']);
  const context = await browser.newContext();
  await (await context.newPage()).goto(`${site}/context`);
  await context.close();
  for (const path of ['/page', '/fetch', '/worker.js', '/from-worker', '/context']) expect(heard.get(path), path).toBe('en-US');

  await request.get(`${site}/api`);
  expect(heard.has('/api')).toBe(true);
  expect(heard.get('/api')).toBeUndefined();
});

test('requests of a page come from its browser', async ({ page, context, request }) => {
  await page.goto(`${site}/page`);
  await page.request.get(`${site}/of-page`);
  await context.request.get(`${site}/of-context`);
  for (const path of ['/of-page', '/of-context']) expect(agents.get(path), path).toBe(agents.get('/page'));
  await page.request.get(`${site}/named`, { headers: { 'User-Agent': 'Named' } });
  expect(agents.get('/named')).toBe('Named');
  await request.get(`${site}/alone`);
  expect(agents.get('/alone')).not.toContain('Chrome');
});

test.describe('with a user agent', () => {
  test.use({ userAgent: 'Mine' });

  test('that and the language are said', async ({ page }) => {
    await page.request.get(`${site}/of-page`);
    expect(agents.get('/of-page')).toBe('Mine');
    await page.goto(`${site}/page`);
    expect(await page.evaluate(() => navigator.userAgent)).toBe('Mine');
    expect(heard.get('/page')).toBe('en-US');
  });
});

test.describe('with a locale', () => {
  test.use({ locale: 'de-DE' });

  test('the language is that one, and the browser keeps its name', async ({ page }) => {
    await page.goto(`${site}/page`);
    expect(heard.get('/page')).toBe('de-DE');
    expect(await page.evaluate(() => navigator.userAgent)).toMatch(/Chrome\/\d+/);
  });
});
