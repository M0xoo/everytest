import { expect, test } from '@playwright/test';

const SIZE = 3_000_000;

test.beforeEach(async ({ page }) => {
  await page.setContent('<a download="big.txt">save</a>');
  await page.evaluate((size) => {
    const text = Array.from({ length: size }, (_, at) => at % 10).join('');
    document.querySelector('a')!.href = URL.createObjectURL(new Blob([text]));
  }, SIZE);
});

test('reads a download piece by piece', async ({ page }) => {
  const [download] = await Promise.all([page.waitForEvent('download'), page.click('a')]);
  const pieces: Buffer[] = [];
  for await (const piece of await download.createReadStream()) pieces.push(piece as Buffer);
  const whole = Buffer.concat(pieces);
  expect(pieces.length).toBeGreaterThan(1);
  expect(whole.length).toBe(SIZE);
  expect(whole.toString().slice(0, 12)).toBe('012345678901');
});

test('tells listeners', async ({ page }) => {
  const [download] = await Promise.all([page.waitForEvent('download'), page.click('a')]);
  const stream = await download.createReadStream();
  let length = 0;
  await new Promise<void>((resolve, reject) => {
    stream.on('data', (piece) => (length += piece.length));
    stream.on('end', () => resolve());
    stream.on('error', reject);
  });
  expect(length).toBe(SIZE);
});

test('has nothing of a download that was not accepted', async ({ browser }) => {
  const context = await browser.newContext({ acceptDownloads: false });
  const page = await context.newPage();
  await page.setContent('<a href="data:application/octet-stream,x" download="x.txt">save</a>');
  const [download] = await Promise.all([page.waitForEvent('download'), page.click('a')]);
  await expect(download.createReadStream()).rejects.toThrow('acceptDownloads');
  await context.close();
});
