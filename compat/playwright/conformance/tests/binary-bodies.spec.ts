import { expect, test } from '@playwright/test';

test('answers a request that sends halves of characters', async ({ page }) => {
  await page.goto('/network');
  const seen: number[][] = [];
  page.on('request', (request) => {
    if (request.url().endsWith('/api/binary')) seen.push([...request.postDataBuffer()!]);
  });
  await page.route('**/api/binary', async (route) => {
    seen.push([...route.request().postDataBuffer()!]);
    await route.fulfill({ body: 'answered' });
  });
  const bytes = [0xed, 0xa0, 0x80, 0x00, 0xff, 0xed, 0xb0, 0x80];
  const answer = await page.evaluate(async (bytes) => {
    const response = await fetch('/api/binary', { method: 'POST', body: new Uint8Array(bytes) });
    return response.text();
  }, bytes);
  expect(answer).toBe('answered');
  expect(seen).toEqual([bytes, bytes]);
});
