import { test, expect, type Page } from '@playwright/test';

test.describe('a place', () => {
  test.use({ locale: 'fr-FR', timezoneId: 'Asia/Tokyo', geolocation: { latitude: 48.8, longitude: 2.3 }, permissions: ['geolocation'] });

  test('is what the page sees', async ({ page, context }) => {
    await page.goto('/');
    expect(await page.evaluate(() => [navigator.language, new Date(0).getHours(), (1234.5).toLocaleString()])).toEqual(['fr-FR', 9, '1\u202f234,5']);
    const where = () => page.evaluate(() => new Promise((resolve) => navigator.geolocation.getCurrentPosition(({ coords }) => resolve([coords.latitude, coords.longitude]), () => resolve('refused'))));
    expect(await where()).toEqual([48.8, 2.3]);
    await context.setGeolocation({ latitude: 1, longitude: 2 });
    expect(await where()).toEqual([1, 2]);
    await context.clearPermissions();
    const state = () => page.evaluate(async () => (await navigator.permissions.query({ name: 'geolocation' })).state);
    expect(await state()).not.toBe('granted');
    await context.grantPermissions(['geolocation'], { origin: 'http://127.0.0.1:4197' });
    expect(await state()).toBe('granted');
  });
});

test.describe('dark', () => {
  test.use({ colorScheme: 'dark' });

  test('is a preference that can change', async ({ page }) => {
    const asks = (query: string) => page.evaluate((query) => matchMedia(query).matches, query);
    expect(await asks('(prefers-color-scheme: dark)')).toBe(true);
    await page.emulateMedia({ reducedMotion: 'reduce' });
    expect(await asks('(prefers-color-scheme: dark)')).toBe(true);
    expect(await asks('(prefers-reduced-motion: reduce)')).toBe(true);
    await page.emulateMedia({ colorScheme: 'light', media: 'print' });
    expect(await asks('(prefers-color-scheme: dark)')).toBe(false);
    expect(await asks('print')).toBe(true);
  });
});

test.describe('a phone', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 400, height: 700 } });

  test('is touched', async ({ page }) => {
    await page.goto('/form');
    await page.evaluate(() => addEventListener('touchstart', () => document.body.setAttribute('data-touched', String(Number(document.body.dataset.touched ?? 0) + 1))));
    await page.getByLabel('Agree').tap();
    await expect(page.getByLabel('Agree')).toBeChecked();
    await page.touchscreen.tap(200, 600);
    await expect(page.locator('body')).toHaveAttribute('data-touched', '2');
  });
});

test('goes offline and back', async ({ page, context }) => {
  await page.goto('/');
  const reach = () => page.evaluate(() => fetch('/api/echo').then((answer) => answer.ok, () => false));
  expect(await reach()).toBe(true);
  await context.setOffline(true);
  expect(await reach()).toBe(false);
  expect(await page.evaluate(() => navigator.onLine)).toBe(false);
  await context.setOffline(false);
  // Chrome answers a moment before requests get through again.
  await expect.poll(reach).toBe(true);
});

test.describe('without scripts', () => {
  test.use({ javaScriptEnabled: false });

  test('nothing arrives', async ({ page }) => {
    await page.goto('/');
    await expect(page.getByRole('heading')).toHaveText('Home');
    await page.waitForTimeout(250);
    await expect(page.locator('#late')).toHaveText('');
  });
});

test.describe('a password', () => {
  test.use({ httpCredentials: { username: 'ada', password: 'secret' } });

  test('is given when asked for', async ({ page, browser }) => {
    await page.goto('/api/private');
    await expect(page.locator('body')).toHaveText('Basic YWRhOnNlY3JldA==');
    const stranger = await browser.newPage({ httpCredentials: { username: 'ada', password: 'wrong' } });
    await stranger.goto('/api/private');
    await expect(stranger.locator('body')).toHaveText('Basic YWRhOndyb25n');
    await stranger.close();
  });
});

const registered = (page: Page) =>
  page.evaluate(async () => {
    await navigator.serviceWorker.register('/api/service.js', { scope: '/' });
    return (await navigator.serviceWorker.getRegistrations()).length;
  });

test('service workers are let in unless told otherwise', async ({ page }) => {
  await page.goto('/');
  expect(await registered(page)).toBe(1);
});

test.describe('without service workers', () => {
  test.use({ serviceWorkers: 'block' });

  test('none is registered', async ({ page }) => {
    await page.goto('/');
    expect(await registered(page)).toBe(0);
  });
});

test('a context of its own is without service workers', async ({ browser }) => {
  const context = await browser.newContext({ serviceWorkers: 'block' });
  const page = await context.newPage();
  await page.goto('/');
  expect(await registered(page)).toBe(0);
  await context.close();
});

test.describe('a context that a test opens itself', () => {
  test.use({ locale: 'fr-FR', userAgent: 'Some browser', contextOptions: { colorScheme: 'dark', userAgent: 'Another one' } });
  const look = () => [navigator.language, matchMedia('(prefers-color-scheme: dark)').matches, navigator.userAgent];

  let before: unknown[];
  test.beforeAll(async ({ browser }) => {
    const page = await browser.newPage();
    before = await page.evaluate(look);
    await page.close();
  });

  test('has the options of the test', async ({ browser }) => {
    const page = await browser.newPage();
    expect(await page.evaluate(look)).toEqual(['fr-FR', true, 'Some browser']);
    expect(before).toEqual(['fr-FR', true, 'Some browser']);
    await page.close();
  });

  test('has the same ones as the context that is there', async ({ page }) => {
    expect(await page.evaluate(look)).toEqual(['fr-FR', true, 'Some browser']);
  });

  test('has its own options before those of the test', async ({ browser }) => {
    const page = await browser.newPage({ locale: 'de-DE' });
    expect(await page.evaluate(look)).toEqual(['de-DE', true, 'Some browser']);
    await page.close();
  });
});
