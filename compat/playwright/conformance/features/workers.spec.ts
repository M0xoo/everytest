import { createServer, type Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { expect, test } from '@playwright/test';

const FILES: Record<string, [string, string]> = {
  '/': ['text/html', '<title>host</title>'],
  '/worker.js': ['text/javascript', `
    self.count = 1;
    self.add = (by) => (self.count += by);
    self.onmessage = async ({ data }) => {
      if (data === 'fetch') postMessage(await (await fetch('/data')).text());
      if (data === 'log') console.log('from the worker', 7, { a: 1 });
      if (data === 'throw') throw new Error('broken worker');
    };`],
  '/data': ['text/plain', 'from the server'],
  '/service.js': ['text/javascript', `
    self.addEventListener('install', () => self.skipWaiting());
    self.addEventListener('activate', (event) => event.waitUntil(self.clients.claim()));
    self.kind = 'service';`],
};

let server: Server;
let site: string;

test.beforeAll(async () => {
  server = createServer((request, response) => {
    const [type, body] = FILES[request.url!] ?? ['text/plain', ''];
    response.writeHead(200, { 'content-type': type }).end(body);
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  site = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

test.afterAll(() => {
  server.close();
});

const start = () => {
  const worker = new Worker('/worker.js');
  worker.onmessage = ({ data }) => (document.title = data);
  (window as any).worker = worker;
};

test('tells of workers that start and end', async ({ page }) => {
  await page.goto(site);
  expect(page.workers()).toEqual([]);
  const [worker] = await Promise.all([page.waitForEvent('worker'), page.evaluate(start)]);
  expect(worker.url()).toBe(`${site}/worker.js`);
  expect(page.workers()).toHaveLength(1);
  expect(page.workers()[0]).toBe(worker);
  let closed: unknown;
  worker.on('close', (gone) => (closed = gone));
  await Promise.all([worker.waitForEvent('close'), page.evaluate(() => (window as any).worker.terminate())]);
  expect(closed).toBe(worker);
  expect(page.workers()).toEqual([]);
});

test('runs functions in a worker', async ({ page }) => {
  await page.goto(site);
  const [worker] = await Promise.all([page.waitForEvent('worker'), page.evaluate(start)]);
  await expect.poll(() => worker.evaluate(() => (self as any).count)).toBe(1);
  expect(await worker.evaluate((by) => (self as any).add(by), 4)).toBe(5);
  expect(await worker.evaluate('self.count')).toBe(5);
  expect(await worker.evaluate(async ({ at }) => ({ at, when: await Promise.resolve(at.getTime()) }), { at: new Date(5) }))
    .toEqual({ at: new Date(5), when: 5 });
  const list = await worker.evaluateHandle(() => ({ items: [1, 2] }));
  expect(await list.evaluate(({ items }) => items.length)).toBe(2);
  expect(await list.jsonValue()).toEqual({ items: [1, 2] });
  expect(await worker.evaluate(({ items }) => items[1], list)).toBe(2);
  expect(await worker.evaluate(() => typeof document)).toBe('undefined');
  await expect(worker.evaluate(() => { throw new Error('no'); })).rejects.toThrow('no');
});

test('hears what a worker logs and what goes wrong in it', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto(site);
  const [worker] = await Promise.all([page.waitForEvent('worker'), page.evaluate(start)]);
  const [message] = await Promise.all([page.waitForEvent('console'), page.evaluate(() => (window as any).worker.postMessage('log'))]);
  expect(message.text()).toBe('from the worker 7 {a: 1}');
  expect(message.type()).toBe('log');
  expect(message.location().url).toBe(`${site}/worker.js`);
  expect(await message.args()[2].jsonValue()).toEqual({ a: 1 });
  expect(message.worker()).toBe(worker);
  await Promise.all([page.waitForEvent('pageerror'), page.evaluate(() => (window as any).worker.postMessage('throw'))]);
  expect(errors).toEqual(['broken worker']);
});

test('answers and sees what a worker asks for', async ({ page }) => {
  const asked: string[] = [];
  page.on('request', (request) => asked.push(new URL(request.url()).pathname));
  await page.route('**/data', (route) => route.fulfill({ body: 'from the test' }));
  await page.goto(site);
  await Promise.all([page.waitForEvent('worker'), page.evaluate(start)]);
  const response = page.waitForResponse('**/data');
  await page.evaluate(() => (window as any).worker.postMessage('fetch'));
  await expect(page).toHaveTitle('from the test');
  expect(await (await response).text()).toBe('from the test');
  expect(asked).toEqual(['/', '/worker.js', '/data']);
  await page.unroute('**/data');
  await page.evaluate(() => (window as any).worker.postMessage('fetch'));
  await expect(page).toHaveTitle('from the server');
});

test('finds workers of a page that is left', async ({ page }) => {
  await page.goto(site);
  const [worker] = await Promise.all([page.waitForEvent('worker'), page.evaluate(start)]);
  await Promise.all([worker.waitForEvent('close'), page.goto('about:blank')]);
  expect(page.workers()).toEqual([]);
});

test('finds workers from a blob, and those of workers', async ({ page }) => {
  await page.goto(site);
  const found: string[] = [];
  page.on('worker', (worker) => found.push(worker.url().slice(0, 5)));
  await page.evaluate(() => {
    const url = (code: string) => URL.createObjectURL(new Blob([code], { type: 'text/javascript' }));
    (window as any).worker = new Worker(url(`self.inner = new Worker(${JSON.stringify(url('self.x = 1'))})`));
  });
  await expect.poll(() => found.length).toBeGreaterThan(0);
  expect(found[0]).toBe('blob:');
});

test('finds service workers', async ({ context, page }) => {
  await page.goto(site);
  expect(context.serviceWorkers()).toEqual([]);
  const [worker] = await Promise.all([
    context.waitForEvent('serviceworker'),
    page.evaluate(() => navigator.serviceWorker.register('/service.js').then(() => undefined)),
  ]);
  expect(worker.url()).toBe(`${site}/service.js`);
  expect(context.serviceWorkers()).toHaveLength(1);
  await expect.poll(() => worker.evaluate(() => (self as any).kind)).toBe('service');
  expect(page.workers()).toEqual([]);
});

test('takes no service worker for a page', async ({ context, page }) => {
  await page.goto(site);
  await Promise.all([
    context.waitForEvent('serviceworker'),
    page.evaluate(() => navigator.serviceWorker.register('/service.js').then(() => undefined)),
  ]);
  expect(context.pages()).toEqual([page]);
  const [popup] = await Promise.all([page.waitForEvent('popup'), page.evaluate((to) => void window.open(to), site)]);
  const [tab] = await Promise.all([context.waitForEvent('page'), context.newPage()]);
  await tab.goto(site);
  expect(context.pages()).toEqual([page, popup, tab]);
  for (const [index, each] of context.pages().entries()) {
    await each.setViewportSize({ width: 500 + index, height: 400 });
    expect(await each.evaluate(() => innerWidth)).toBe(500 + index);
  }
  await tab.close();
  await popup.close();
  expect(context.pages()).toEqual([page]);
});
