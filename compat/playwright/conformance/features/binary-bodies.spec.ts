import { expect, test } from '@playwright/test';

const bodies = {
  'halves of characters': Buffer.from([0xed, 0xa0, 0x80, 0x00, 0xff, 0xed, 0xb0, 0x80]),
  'a large file': Buffer.from(Array.from({ length: 300_000 }, (_, at) => (Math.imul(at + 1, 2654435761) >>> 24) & 0xff)),
};

for (const [name, body] of Object.entries(bodies)) {
  test(`answers a request that sends ${name}`, async ({ page }) => {
    await page.goto('/network');
    const seen: Buffer[] = [];
    page.on('request', (request) => {
      if (request.url().endsWith('/api/binary')) seen.push(request.postDataBuffer()!);
    });
    await page.route('**/api/binary', async (route) => {
      seen.push(route.request().postDataBuffer()!);
      await route.fulfill({ body: 'answered' });
    });
    const answer = await page.evaluate(async (text) => {
      const body = Uint8Array.from(atob(text), (character) => character.charCodeAt(0));
      const response = await fetch('/api/binary', { method: 'POST', headers: { 'content-type': 'application/octet-stream' }, body });
      return response.text();
    }, body.toString('base64'));
    expect(answer).toBe('answered');
    expect(seen.length).toBe(2);
    for (const sent of seen) expect(sent.equals(body)).toBe(true);
  });
}
