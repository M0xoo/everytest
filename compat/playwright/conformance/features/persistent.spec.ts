import { chromium, expect, test } from '@playwright/test';
import { existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const answer = { contentType: 'text/html', body: '<title>shop</title>' };
let folder: string;

test.beforeEach(() => {
  folder = mkdtempSync(join(tmpdir(), 'profile-'));
});

test.afterEach(() => {
  rmSync(folder, { recursive: true, force: true });
});

test('keeps what a site stored in a folder', async () => {
  const open = () => chromium.launchPersistentContext(folder, { viewport: { width: 500, height: 400 }, locale: 'de-DE' });
  let context = await open();
  expect(context.pages()).toHaveLength(1);
  await context.route('**/*', (route) => route.fulfill(answer));
  let [page] = context.pages();
  expect(page.url()).toBe('about:blank');
  await page.goto('http://shop.test/');
  expect(await page.evaluate(() => [innerWidth, navigator.language])).toEqual([500, 'de-DE']);
  await page.evaluate(() => localStorage.setItem('cart', 'lamp'));
  await context.addCookies([{ name: 'seen', value: 'yes', url: 'http://shop.test', expires: Date.now() / 1000 + 3600 }]);
  await context.close();
  expect(page.isClosed()).toBe(true);
  expect(readdirSync(folder)).not.toHaveLength(0);

  context = await open();
  await context.route('**/*', (route) => route.fulfill(answer));
  page = await context.newPage();
  expect(context.pages()).toHaveLength(2);
  await page.goto('http://shop.test/');
  expect(await page.evaluate(() => localStorage.getItem('cart'))).toBe('lamp');
  expect((await context.cookies()).map(({ name, value }) => [name, value])).toEqual([['seen', 'yes']]);
  await context.close();
});

test('makes a folder of its own when it gets none', async () => {
  const context = await chromium.launchPersistentContext('');
  const [page] = context.pages();
  await page.setContent('<button onclick="window.open(`about:blank`)">more</button>');
  const [popup] = await Promise.all([context.waitForEvent('page'), page.getByRole('button').click()]);
  expect(await popup.opener()).toBe(page);
  expect(context.pages()).toHaveLength(2);
  let closed = false;
  context.on('close', () => (closed = true));
  await context.close();
  expect(closed).toBe(true);
});

test('keeps profiles apart', async () => {
  const other = join(folder, 'other');
  const contexts = await Promise.all([join(folder, 'one'), other].map((at) => chromium.launchPersistentContext(at)));
  await contexts[0].addCookies([{ name: 'a', value: '1', url: 'http://shop.test' }]);
  expect(await contexts[1].cookies()).toEqual([]);
  await Promise.all(contexts.map((context) => context.close()));
  expect(existsSync(other)).toBe(true);
});
