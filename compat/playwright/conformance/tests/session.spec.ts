import { readFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';

const HERE = 'http://127.0.0.1:4197';
test('reads, adds and clears cookies', async ({ page, context }) => {
  await context.addCookies([{ name: 'a', value: '1', url: HERE }, { name: 'b', value: '2', domain: '127.0.0.1', path: '/form', httpOnly: true, sameSite: 'Strict' }]);
  await page.goto('/cookie');
  await expect(page.locator('#seen')).toHaveText('a=1');
  const sorted = async (urls?: string) => (await context.cookies(urls)).sort((x, y) => x.name.localeCompare(y.name));
  expect(await sorted()).toEqual([
    { name: 'a', value: '1', domain: '127.0.0.1', path: '/', expires: -1, httpOnly: false, secure: false, sameSite: 'Lax' },
    { name: 'b', value: '2', domain: '127.0.0.1', path: '/form', expires: -1, httpOnly: true, secure: false, sameSite: 'Strict' },
    { name: 'visited', value: 'yes', domain: '127.0.0.1', path: '/', expires: -1, httpOnly: false, secure: false, sameSite: 'Lax' },
  ]);
  expect((await sorted(HERE)).map(({ name }) => name)).toEqual(['a', 'visited']);
  await context.clearCookies({ name: /^v/ });
  expect((await sorted()).map(({ name }) => name)).toEqual(['a', 'b']);
  await context.clearCookies();
  expect(await context.cookies()).toEqual([]);
  await expect(context.addCookies([{ name: 'x', value: '1' }])).rejects.toThrow(/url or a domain/);
});
test('stores a session and starts another one with it', async ({ page, context, browser }, info) => {
  await page.goto('/cookie');
  await page.evaluate(() => { localStorage.token = 'secret'; sessionStorage.gone = '1'; });
  await page.goto('http://localhost:4197/form');
  await page.evaluate(() => { localStorage.other = 'x'; });
  const path = info.outputPath('state.json');
  const state = await context.storageState({ path });
  expect(JSON.parse(readFileSync(path, 'utf8'))).toEqual(state);
  expect(state.cookies.map(({ name, value }) => [name, value])).toEqual([['visited', 'yes']]);
  expect(state.origins.sort((x, y) => x.origin.localeCompare(y.origin))).toEqual([
    { origin: HERE, localStorage: [{ name: 'token', value: 'secret' }] },
    { origin: 'http://localhost:4197', localStorage: [{ name: 'other', value: 'x' }] },
  ]);
  expect(context.pages().length).toBe(1);

  const second = await browser.newContext({ storageState: path, baseURL: HERE });
  const there = await second.newPage();
  expect(there.url()).toBe('about:blank');
  await there.goto('/cookie');
  await expect(there.locator('#seen')).toHaveText('visited=yes');
  expect(await there.evaluate(() => [localStorage.token, sessionStorage.gone, history.length])).toEqual(['secret', undefined, 2]);
  await second.close();
});
test.describe('a stored session for every test', () => {
  test.use({ storageState: { cookies: [{ name: 'who', value: 'ada', domain: '127.0.0.1', path: '/', expires: -1, httpOnly: false, secure: false, sameSite: 'Lax' }], origins: [{ origin: HERE, localStorage: [{ name: 'theme', value: 'dark' }] }] } });
  for (const round of [1, 2]) test(`is there from the start ${round}`, async ({ page, request }) => {
    await page.goto('/cookie');
    await expect(page.locator('#seen')).toHaveText('who=ada');
    expect(await page.evaluate(() => { const { theme } = localStorage; localStorage.theme = 'light'; return theme; })).toBe('dark');
    expect((await (await request.get('/api/echo')).json()).cookie).toBe('who=ada');
  });
});
test('is not left for the next test', async ({ page }) => {
  await page.goto('/cookie');
  await expect(page.locator('#seen')).toHaveText('none');
  expect(await page.evaluate(() => localStorage.length)).toBe(0);
});
for (const round of [1, 2, 3]) test(`the mouse is not left for the next test either ${round}`, async ({ page }) => {
  await page.setContent('<style>body:hover { color: red }</style><p style="height: 500px">Here</p>');
  const colour = () => page.evaluate(() => getComputedStyle(document.body).color);
  await page.evaluate(() => new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn))));
  expect(await colour()).toBe('rgb(0, 0, 0)');
  await page.locator('p').hover();
  expect(await colour()).toBe('rgb(255, 0, 0)');
});
test.describe('extra headers', () => {
  test.use({ extraHTTPHeaders: { 'x-extra': 'from options' } });
  test('are sent', async ({ page, context }) => {
    const seen = async () => { await page.goto('/api/echo'); return JSON.parse(await page.locator('body').innerText()).extra; };
    expect(await seen()).toBe('from options');
    await context.setExtraHTTPHeaders({ 'x-extra': 'context' });
    expect(await seen()).toBe('context');
    await page.setExtraHTTPHeaders({ 'x-extra': 'page' });
    expect(await seen()).toBe('page');
  });
});
test('knows the size of the page', async ({ page }) => {
  expect(page.viewportSize()).toEqual({ width: 1280, height: 720 });
  await page.setViewportSize({ width: 300, height: 200 });
  expect(page.viewportSize()).toEqual({ width: 300, height: 200 });
});
