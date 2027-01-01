import { expect, test, type Page } from '@playwright/test';

/** A page whose requests all go through a service worker that sends them on. */
async function open(page: Page) {
  await page.goto('/');
  await page.evaluate(async () => {
    const isTaken = new Promise((resolve) => (navigator.serviceWorker.oncontrollerchange = resolve));
    await navigator.serviceWorker.register('/api/passes.js', { scope: '/' });
    if (!navigator.serviceWorker.controller) await isTaken;
  });
}
const ask = (page: Page, url: string, init: RequestInit = {}) =>
  page.evaluate(([url, init]) => fetch(url, init).then((answer) => answer.text(), (error) => String(error)), [url, init] as const);

test('a route of the context answers what a service worker sends on', async ({ page, context }) => {
  const seen: string[] = [];
  await context.route('https://sync.example.test/**', async (route) => {
    const request = route.request();
    seen.push(`${request.method()} ${new URL(request.url()).pathname} ${request.postData()} ${request.headers()['x-token']}`);
    await route.fulfill({ body: 'from the route' });
  });
  await open(page);
  expect(await ask(page, 'https://sync.example.test/up', { method: 'POST', body: 'a budget', headers: { 'x-token': 'one' } })).toBe('from the route');
  expect(seen).toEqual(['POST /up a budget one']);
});

test('a route that comes after the service worker does too, until it is taken away', async ({ page, context }) => {
  await open(page);
  await context.route('**/api/echo', (route) => route.fulfill({ body: 'from the route' }));
  expect(await ask(page, '/api/echo')).toBe('from the route');
  await context.unroute('**/api/echo');
  expect(await ask(page, '/api/echo')).toContain('"method":"GET"');
});
