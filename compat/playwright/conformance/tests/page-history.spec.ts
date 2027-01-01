import { expect, test } from '@playwright/test';
import { asked } from './past';

const site = 'http://shop.test/';

test.beforeEach(async ({ page }) => {
  await page.route('**/*', (route) => route.fulfill({ contentType: 'text/html', body: '<!DOCTYPE html><title>shop</title>' }));
});

test('remembers what a page logged', async ({ page }) => {
  await page.goto(site);
  await page.evaluate(() => { console.log('one'); console.warn('two'); });
  expect((await page.consoleMessages()).map((message) => [message.type(), message.text()])).toEqual([['log', 'one'], ['warning', 'two']]);
  await page.goto(`${site}next`);
  await page.evaluate(() => console.log('three'));
  expect((await page.consoleMessages()).map((message) => message.text())).toEqual(['three']);
  expect(await page.consoleMessages({ filter: 'since-navigation' })).toHaveLength(1);
  expect((await page.consoleMessages({ filter: 'all' })).map((message) => message.text())).toEqual(['one', 'two', 'three']);
  await page.clearConsoleMessages();
  expect(await page.consoleMessages({ filter: 'all' })).toEqual([]);
});

test('remembers no more than there is room for', async ({ page }) => {
  await page.goto(site);
  await page.evaluate(() => { for (let i = 0; i < 250; i++) console.log(`line ${i}`); });
  const all = await page.consoleMessages();
  expect(all.length).toBeGreaterThanOrEqual(100);
  expect(all.length).toBeLessThanOrEqual(200);
  expect(all.at(-1)!.text()).toBe('line 249');
});

test('remembers errors', async ({ page }) => {
  await page.goto(site);
  await page.evaluate(() => new Promise<void>((done) => { setTimeout(() => { setTimeout(done, 20); throw new TypeError('oh'); }); }));
  const [error] = await page.pageErrors();
  expect([error.name, error.message]).toEqual(['TypeError', 'oh']);
  await page.clearPageErrors();
  expect(await page.pageErrors({ filter: 'all' })).toEqual([]);
});

test('remembers requests', async ({ page }) => {
  await page.goto(site);
  await page.evaluate(() => fetch('/data').then((answer) => answer.text()));
  expect((await page.requests()).map((request) => new URL(request.url()).pathname)).toEqual(['/', '/data']);
  expect((await page.requests())[1].resourceType()).toBe('fetch');
});

test('remembers requests for a file that the test imports, in every page', async ({ page, context }) => {
  await page.goto(site);
  const other = await context.newPage();
  await other.route('**/*', (route) => route.fulfill({ contentType: 'text/html', body: '' }));
  await other.goto(`${site}other`);
  await other.goto(`${site}next`);
  expect([await asked(page), await asked(other)]).toEqual([['/'], ['/other', '/next']]);
});
