// Signing in, and the way back to where somebody wanted to go.
import { expect, test } from './shop';

test('whoever is not signed in signs in first, and comes back', async ({ pages, page }) => {
  await page.goto(`${pages.address}/runs/r_214?test=x%23y`);
  await expect(page.getByRole('heading', { name: 'Hello. Who are you?' })).toBeVisible();
  await page.getByRole('link', { name: 'Go on with GitHub' }).click();
  await expect(page).toHaveURL(`${pages.address}/runs/r_214?test=x%23y`);
});

test('the way that was used last comes first', async ({ pages, page }) => {
  await page.goto(`${pages.address}/sign-in`);
  await page.getByRole('link', { name: 'GitLab' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Nothing has been sent yet');
  await page.locator('.switch summary').click();
  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page.getByRole('link', { name: 'Go on with GitLab' })).toBeVisible();
  await expect(page.getByText('You used it last time on this computer.')).toBeVisible();
  await page.goto(`${pages.address}/acme`);
  await expect(page).toHaveURL(`${pages.address}/sign-in?page=%2Facme`);
});

test('a command that waits gets its answer from the same page', async ({ pages, page }) => {
  await page.goto(`${pages.address}/sign-in?port=4321&challenge=abc`);
  await expect(page.getByText('This signs in the everytest command on this computer.')).toBeVisible();
  await page.getByRole('link', { name: 'Go on with GitHub' }).click();
  await expect(page.locator('body')).toHaveText('{"way":"github","port":"4321","challenge":"abc"}');
});

test('says why it did not work, as text', async ({ pages, page }) => {
  await page.goto(`${pages.address}/sign-in?error=${encodeURIComponent('<b>Nobody</b> agreed to this')}`);
  await expect(page.getByRole('alert')).toHaveText('<b>Nobody</b> agreed to this');
});

test('nothing from elsewhere runs in the pages, and none is put in a frame', async ({ pages, request }) => {
  const page = await request.get(`${pages.address}/acme`);
  expect(page.status()).toBe(200);
  const headers = page.headers();
  expect(headers['content-security-policy']).toContain("default-src 'none'; script-src 'self'");
  expect(headers['content-security-policy']).toContain("frame-ancestors 'none'");
  expect(headers['content-type']).toBe('text/html; charset=utf-8');
  expect(headers['cache-control']).toBe('no-store');
  expect((await request.get(`${pages.address}/-/nothing.js`)).status()).toBe(404);
});
