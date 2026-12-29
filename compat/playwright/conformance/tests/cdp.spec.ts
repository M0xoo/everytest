import { expect, test } from '@playwright/test';

test('speaks the protocol of the browser', async ({ page, context }) => {
  await page.goto('/form');
  const cdp = await context.newCDPSession(page);
  const { result } = await cdp.send('Runtime.evaluate', { expression: '1 + 2' });
  expect(result).toEqual({ type: 'number', value: 3, description: '3' });
  await page.getByLabel('Name').focus();
  await cdp.send('Input.imeSetComposition', { text: 'か', selectionStart: 1, selectionEnd: 1 });
  await expect(page.getByLabel('Name')).toHaveValue('か');
  await cdp.send('Input.insertText', { text: 'かな' });
  await expect(page.getByLabel('Name')).toHaveValue('かな');
  await expect(cdp.send('Input.insertText', {} as never)).rejects.toThrow(/Invalid parameters/);
  await cdp.detach();
  await expect(cdp.send('Runtime.evaluate', { expression: '1' })).rejects.toThrow(/closed/);
});

test('hears what the browser tells', async ({ page }) => {
  const cdp = await page.context().newCDPSession(page);
  const seen: string[] = [];
  cdp.on('Network.requestWillBeSent', (event) => seen.push(event.request.method));
  await cdp.send('Network.enable');
  const loaded = new Promise<number>((resolve) => cdp.once('Network.responseReceived', ({ response }) => resolve(response.status)));
  await page.goto('/form');
  expect(await loaded).toBe(200);
  expect(seen).toEqual(['GET']);
});

test('does not wait for anybody to go on', async ({ page }) => {
  await page.pause();
});

test('brings a page to the front', async ({ page, context }) => {
  await page.goto('/form');
  await context.newPage();
  await page.bringToFront();
  expect(await page.evaluate(() => document.visibilityState)).toBe('visible');
});
