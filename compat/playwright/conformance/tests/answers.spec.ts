import { expect, test } from '@playwright/test';

test('answers with the response a page came with', async ({ page }) => {
  const response = await page.goto('/form');
  expect(response!.status()).toBe(200);
  expect(response!.ok()).toBe(true);
  expect(response!.headers()['content-type']).toBe('text/html');
  expect(await response!.text()).toContain('Colour');
  expect(response!.request().isNavigationRequest()).toBe(true);
  const missing = await page.goto('/nowhere');
  expect(missing?.status()).toBe(404);
  expect(missing?.url()).toContain('/nowhere');
});

test('answers with the last response of a redirect', async ({ page }) => {
  const response = await page.goto('/api/moved?status=302');
  expect(response!.status()).toBe(200);
  expect(response!.url()).toContain('/api/echo');
  expect(response!.request().redirectedFrom()!.url()).toContain('/api/moved');
});

test('answers null when nothing was asked of a server', async ({ page }) => {
  expect(await page.goto('about:blank')).toBeNull();
  await page.goto('/form');
  const url = page.url();
  expect(await page.goto(`${url}#part`)).toBeNull();
  expect(await page.goForward()).toBeNull();
});

test('answers with the response when reloading and going through history', async ({ page }) => {
  await page.goto('/');
  const reloaded = await page.reload();
  expect(reloaded!.status()).toBe(200);
  await page.goto('/form');
  const back = await page.goBack();
  expect(new URL(back!.url()).pathname).toBe('/');
  const forward = await page.goForward();
  expect(new URL(forward!.url()).pathname).toBe('/form');
});

test('answers with the response of a frame', async ({ page }) => {
  await page.goto('/frames');
  const frame = page.frames()[1];
  const response = await frame.goto('/form');
  expect(response!.status()).toBe(200);
  expect(response!.frame() === frame).toBe(true);
});
