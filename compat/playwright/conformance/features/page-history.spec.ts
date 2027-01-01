import { expect, test } from '@playwright/test';
import { createServer } from 'node:http';
import type { AddressInfo } from 'node:net';

const site = 'http://shop.test/';

test.beforeEach(async ({ page }) => {
  await page.route('**/*', (route) => route.fulfill({ contentType: 'text/html', body: '<title>shop</title>', headers: { 'x-many': 'a' } }));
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

test('reads and changes what is stored', async ({ page }) => {
  await page.goto(site);
  await page.localStorage.setItem('cart', 'lamp');
  await page.localStorage.setItem('size', '2');
  expect(await page.localStorage.getItem('cart')).toBe('lamp');
  expect(await page.localStorage.getItem('nothing')).toBeNull();
  expect((await page.localStorage.items()).sort((a, b) => a.name.localeCompare(b.name))).toEqual([{ name: 'cart', value: 'lamp' }, { name: 'size', value: '2' }]);
  expect(await page.evaluate(() => localStorage.cart)).toBe('lamp');
  await page.localStorage.removeItem('cart');
  expect(await page.localStorage.items()).toHaveLength(1);
  await page.localStorage.clear();
  expect(await page.localStorage.items()).toEqual([]);
  await page.sessionStorage.setItem('tab', 'this');
  expect(await page.evaluate(() => [sessionStorage.tab, localStorage.length])).toEqual(['this', 0]);
});

test('hears of its pages in the context', async ({ context, page }) => {
  const heard: string[] = [];
  context.on('pageload', (which) => heard.push(`load ${which === page}`));
  context.on('pageclose', (which) => heard.push(`close ${which === page}`));
  await page.goto(site);
  await page.close();
  expect(heard).toEqual(['load true', 'close true']);
});

test('hears of closed dialogs', async ({ page, context }) => {
  await page.goto(site);
  const heard: string[] = [];
  page.on('dialog', (dialog) => dialog.accept('blue'));
  page.on('dialogclosed', (dialog) => heard.push(`page ${dialog.message()}`));
  context.on('dialogclosed', (dialog) => heard.push(`context ${dialog.type()}`));
  expect(await page.evaluate(() => prompt('colour?'))).toBe('blue');
  await expect.poll(() => heard.length).toBe(2);
  expect(heard.sort()).toEqual(['context prompt', 'page colour?']);
});

test('gives all values of a header', async ({ page }) => {
  const response = await page.goto(site);
  expect(await response!.headerValues('X-Many')).toEqual(['a']);
  expect(await response!.headerValues('x-none')).toEqual([]);
});

test('gives the members of an object', async ({ page }) => {
  const handle = await page.evaluateHandle(() => ({ first: 1, second: { deep: true } }));
  const members = await handle.getProperties();
  expect([...members.keys()]).toEqual(['first', 'second']);
  expect(await members.get('second')!.jsonValue()).toEqual({ deep: true });
  expect(await members.get('first')!.jsonValue()).toBe(1);
});

test('finds the element that shows a frame', async ({ page }) => {
  await page.setContent('<iframe id="inner" srcdoc="<p>in</p>"></iframe>');
  await expect(page.frameLocator('#inner').locator('p')).toHaveText('in');
  const element = await page.frames()[1].frameElement();
  expect(await element.getAttribute('id')).toBe('inner');
  expect(await element.contentFrame()).toBe(page.frames()[1]);
});

test('takes a highlight away', async ({ page }) => {
  await page.setContent('<button>go</button>');
  await page.getByRole('button').highlight();
  await page.getByRole('button').hideHighlight();
  await page.getByRole('button').highlight();
  await page.hideHighlight();
  await page.requestGC();
  await expect(page.getByRole('button')).toBeVisible();
});

test('replaces the state of a context', async ({ context, page }) => {
  await page.goto(site);
  await context.addCookies([{ name: 'old', value: '1', url: site }]);
  await page.evaluate(() => localStorage.setItem('old', '1'));
  await context.setStorageState({
    cookies: [{ name: 'new', value: '2', domain: 'shop.test', path: '/', expires: -1, httpOnly: false, secure: false, sameSite: 'Lax' }],
    origins: [{ origin: 'http://shop.test', localStorage: [{ name: 'new', value: '2' }] }],
  });
  expect((await context.cookies()).map((cookie) => cookie.name)).toEqual(['new']);
  const other = await context.newPage();
  await other.route('**/*', (route) => route.fulfill({ contentType: 'text/html', body: '' }));
  await other.goto(site);
  expect(await other.evaluate(() => ({ ...localStorage }))).toEqual({ new: '2' });
});

test('tells of a crash', async ({ page }) => {
  await page.goto(site);
  let crashed: unknown;
  page.on('crash', (which) => (crashed = which));
  page.goto('chrome://crash').catch(() => undefined);
  await page.waitForEvent('crash');
  expect(crashed).toBe(page);
  await expect(page.evaluate(() => 1)).rejects.toThrow(/crash/i);
});

test('signs in and out', async ({ browser }) => {
  const server = createServer((request, response) => {
    const known = request.headers.authorization === `Basic ${Buffer.from('ann:secret').toString('base64')}`;
    response.writeHead(known ? 200 : 401, { 'www-authenticate': 'Basic realm="shop"', 'content-type': 'text/html' }).end(known ? 'in' : 'out');
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  const address = `http://127.0.0.1:${(server.address() as AddressInfo).port}/`;
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.route('**/hidden', (route) => route.fulfill({ body: 'from the test' }));
  expect((await page.goto(address))!.status()).toBe(401);
  await context.setHTTPCredentials({ username: 'ann', password: 'secret' });
  expect((await page.goto(address))!.status()).toBe(200);
  expect(await (await page.goto(`${address}hidden`))!.text()).toBe('from the test');
  await context.close();
  server.close();
});
