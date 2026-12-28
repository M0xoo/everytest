import { chromium, expect, test, type Browser } from '@playwright/test';

const port = 9400 + (process.pid % 500);
const address = `http://127.0.0.1:${port}`;
let running: Browser;

test.beforeAll(async () => {
  running = await chromium.launch({ args: [`--remote-debugging-port=${port}`] });
});

test.afterAll(async () => {
  await running.close();
});

test('joins a browser that runs already', async () => {
  const joined = await chromium.connectOverCDP(address);
  expect(joined.isConnected()).toBe(true);
  expect(joined.version()).toBe(running.version());
  expect(joined.contexts()).toHaveLength(1);
  const [context] = joined.contexts();
  const page = await context.newPage();
  await page.setContent('<b>hi</b><button onclick="document.title = `pressed`">go</button>');
  await expect(page.locator('b')).toHaveText('hi');
  await page.getByRole('button').click();
  await expect(page).toHaveTitle('pressed');
  expect(context.pages()).toContain(page);
  await page.close();
  let gone = false;
  joined.on('disconnected', () => (gone = true));
  await joined.close();
  expect(gone).toBe(true);
  expect(joined.isConnected()).toBe(false);
  expect(running.isConnected()).toBe(true);
});

test('finds the pages that are there', async () => {
  const first = await chromium.connectOverCDP(address);
  const left = await first.contexts()[0].newPage();
  await left.goto('data:text/html,<title>left</title><iframe name=in srcdoc="<i>inside</i>"></iframe>');
  const second = await chromium.connectOverCDP({ endpointURL: address });
  const page = second.contexts()[0].pages().find((page) => page.url().startsWith('data:'))!;
  await expect(page).toHaveTitle('left');
  expect(page.frames()).toHaveLength(2);
  await expect(page.frameLocator('iframe').locator('i')).toHaveText('inside');
  await page.evaluate(() => (document.title = 'changed'));
  await expect(left).toHaveTitle('changed');
  await second.close();
  await expect(left).toHaveTitle('changed');
  await left.close();
  await first.close();
});

test('hears of pages that others open', async () => {
  const first = await chromium.connectOverCDP(address);
  const second = await chromium.connectOverCDP(address);
  const [seen, made] = await Promise.all([second.contexts()[0].waitForEvent('page'), first.contexts()[0].newPage()]);
  await made.setContent('<p>shared</p>');
  await expect(seen.locator('p')).toHaveText('shared');
  await Promise.all([seen.waitForEvent('close'), made.close()]);
  await second.close();
  await first.close();
});

test('opens contexts of its own there', async () => {
  const joined = await chromium.connectOverCDP(address);
  const context = await joined.newContext({ viewport: { width: 321, height: 200 } });
  const page = await context.newPage();
  expect(await page.evaluate(() => innerWidth)).toBe(321);
  expect(joined.contexts()).toHaveLength(2);
  await context.close();
  expect(joined.contexts()).toHaveLength(1);
  await joined.close();
});

test('takes the address of the socket', async () => {
  const { webSocketDebuggerUrl } = await (await fetch(`${address}/json/version`)).json();
  const joined = await chromium.connectOverCDP(webSocketDebuggerUrl);
  const page = await joined.newPage();
  await page.setContent(`<p>${'long '.repeat(40_000)}</p>`);
  expect((await page.content()).length).toBeGreaterThan(200_000);
  await joined.close();
});

test('says that nobody is there', async () => {
  await expect(chromium.connectOverCDP('http://127.0.0.1:9')).rejects.toThrow(/ECONNREFUSED|refused/);
  await expect(chromium.launch({ executablePath: '/no/such/browser' })).rejects.toThrow(/no\/such\/browser/);
});
