import { readFileSync, writeFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';

const PAGE = `data:text/html,<style>
    body { margin: 0; height: 1500px }
    div { position: absolute; left: 20px; width: 100px; height: 50px; background: rgb(0,128,128) }
    .low { top: 1200px }
    .spin { left: 200px; animation: spin 1s infinite linear }
    @keyframes spin { to { transform: rotate(1turn) } }
  </style><div class="box"></div><div class="low"></div>`;
const size = (png: Buffer) => [png.readUInt32BE(16), png.readUInt32BE(20)];

test.use({ viewport: { width: 400, height: 300 } });
test.beforeEach(({ page }) => page.goto(PAGE));

test('shows the part it is asked for', async ({ page }) => {
  expect(size(await page.screenshot())).toEqual([400, 300]);
  expect(size(await page.screenshot({ fullPage: true }))).toEqual([400, 1500]);
  expect(size(await page.screenshot({ clip: { x: 10, y: 10, width: 50, height: 20 } }))).toEqual([50, 20]);
  expect(size(await page.locator('.box').screenshot())).toEqual([100, 50]);
});

test('comes in the format it is asked for', async ({ page }) => {
  const isJpeg = (picture: Buffer) => picture[0] === 0xff && picture[1] === 0xd8;
  const [good, poor] = [await page.screenshot({ type: 'jpeg', quality: 100 }), await page.screenshot({ type: 'jpeg', quality: 1 })];
  expect([isJpeg(good), isJpeg(poor), poor.length < good.length]).toEqual([true, true, true]);
  const path = test.info().outputPath('picture.jpg');
  await page.screenshot({ path });
  expect(isJpeg(readFileSync(path))).toBe(true);
});

test('covers and styles what it is told to', async ({ page }) => {
  const box = page.locator('.box');
  const lime = await page.screenshot({ style: '.box { background: rgb(0,255,0) }' });
  expect(lime.equals(await page.screenshot())).toBe(false);
  expect(lime.equals(await page.screenshot({ mask: [box], maskColor: 'rgb(0,255,0)' }))).toBe(true);
  const stylePath = test.info().outputPath('lime.css');
  writeFileSync(stylePath, '.box { background: rgb(0,255,0) }');
  expect(lime.equals(await page.screenshot({ stylePath }))).toBe(true);
});

test('leaves the background out', async ({ page }) => {
  const white = await page.screenshot();
  expect(white.equals(await page.screenshot({ omitBackground: true }))).toBe(false);
  expect(white.equals(await page.screenshot())).toBe(true);
});

test('holds what moves', async ({ page }) => {
  await page.locator('.box').evaluate((box) => box.classList.add('spin'));
  const still = await page.screenshot({ animations: 'disabled' });
  await page.waitForTimeout(130);
  expect(still.equals(await page.screenshot({ animations: 'disabled' }))).toBe(true);
});

test.describe('on a screen with small dots', () => {
  test.use({ deviceScaleFactor: 2 });

  test('has a dot for each of the page, or of the screen', async ({ page }) => {
    expect(size(await page.screenshot())).toEqual([800, 600]);
    expect(size(await page.screenshot({ scale: 'css' }))).toEqual([400, 300]);
  });
});
