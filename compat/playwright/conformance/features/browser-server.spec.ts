import { chromium, expect, test, type BrowserServer } from '@playwright/test';

let server: BrowserServer;

test.beforeAll(async () => {
  server = await chromium.launchServer();
});

test.afterAll(async () => {
  await server.close();
});

test('connects to a browser server', async () => {
  expect(server.wsEndpoint()).toMatch(/^ws:\/\//);
  expect(server.process().pid).toBeGreaterThan(0);
  const browser = await chromium.connect(server.wsEndpoint());
  expect(browser.isConnected()).toBe(true);
  expect(browser.contexts()).toHaveLength(0);
  const page = await browser.newPage();
  await page.setContent('<button onclick="document.title = `pressed`">go</button>');
  await page.getByRole('button').click();
  await expect(page).toHaveTitle('pressed');
  expect(browser.contexts()).toHaveLength(1);
  let gone = 0;
  browser.on('disconnected', () => gone++);
  await browser.close();
  expect(gone).toBe(1);
  expect(browser.isConnected()).toBe(false);
});

test('keeps those who connect apart', async () => {
  const [first, second] = await Promise.all([chromium.connect(server.wsEndpoint()), chromium.connect({ wsEndpoint: server.wsEndpoint() } as any)]);
  const context = await first.newContext({ viewport: { width: 321, height: 200 } });
  const page = await context.newPage();
  expect(await page.evaluate(() => innerWidth)).toBe(321);
  expect(first.contexts()).toHaveLength(1);
  expect(second.contexts()).toHaveLength(0);
  await second.close();
  expect(await page.evaluate(() => innerHeight)).toBe(200);
  await first.close();
});

test('tells when the server ends', async () => {
  const own = await chromium.launchServer();
  const browser = await chromium.connect(own.wsEndpoint());
  const told: string[] = [];
  own.on('close', () => told.push('server'));
  const gone = new Promise<void>((resolve) => browser.on('disconnected', () => resolve()));
  await own.close();
  await gone;
  expect(browser.isConnected()).toBe(false);
  expect(told).toEqual(['server']);
  await expect(chromium.connect(own.wsEndpoint())).rejects.toThrow();
});

test('can be killed', async () => {
  const own = await chromium.launchServer();
  let isOver = false;
  own.once('close', () => (isOver = true));
  await own.kill();
  await expect.poll(() => isOver).toBe(true);
});
