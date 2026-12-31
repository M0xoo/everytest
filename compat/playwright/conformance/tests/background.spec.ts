import { expect, test } from '@playwright/test';

test('goes on when a page starts a worker', async ({ page }) => {
  await page.goto('/form');
  const answer = await page.evaluate(async () => {
    const worker = new Worker(URL.createObjectURL(new Blob(['onmessage = ({ data }) => postMessage(data * 2)'])));
    const told = new Promise((resolve) => (worker.onmessage = ({ data }) => resolve(data)));
    worker.postMessage(21);
    return told;
  });
  expect(answer).toBe(42);
  await page.fill('#who', 'Ada');
  await page.click('button');
  await expect(page.locator('#done')).toHaveText('Hello Ada?');
});

test('goes on when a page gets a frame and loses it', async ({ page }) => {
  await page.goto('/form');
  await page.evaluate(async () => {
    const frame = document.createElement('iframe');
    frame.src = '/form';
    const loaded = new Promise((resolve) => (frame.onload = resolve));
    document.body.append(frame);
    await loaded;
    frame.remove();
  });
  await page.fill('#who', 'Grace');
  await page.click('button');
  await expect(page.locator('#done')).toHaveText('Hello Grace?');
});
