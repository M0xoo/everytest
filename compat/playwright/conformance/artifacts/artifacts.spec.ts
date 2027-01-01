import fs from 'fs';

import { expect, test } from '@playwright/test';

const page1 = 'data:text/html,<body style="background:tomato;height:2000px">one';

test('passes', async ({ page }) => {
  await page.goto(page1);
  await page.waitForTimeout(300);
  expect(page.viewportSize()).toEqual({ width: 1280, height: 720 });
});

test('fails', async ({ page }) => {
  await page.goto(page1);
  await page.waitForTimeout(300);
  expect(await page.title()).toBe('other');
});

test('two pages, one closed', async ({ page, context }) => {
  await page.goto(page1);
  const second = await context.newPage();
  await second.goto('data:text/html,two');
  await second.waitForTimeout(200);
  await second.close();
  throw new Error('no');
});

test('a context of its own', async ({ browser }) => {
  const context = await browser.newContext();
  const page = await context.newPage();
  await page.goto(page1);
  expect(page.video()).toBeNull();
  await context.close();
  throw new Error('no');
});

test('fails in a hook', async ({ page }) => {
  await page.goto(page1);
  await page.waitForTimeout(200);
});

test.afterEach(async ({}, info) => {
  if (info.title === 'fails in a hook') throw new Error('hook');
});

test('a video by hand', async ({ browser }, info) => {
  const context = await browser.newContext({
    recordVideo: { dir: info.outputPath('videos'), size: { width: 400, height: 300 } },
  });
  const page = await context.newPage();
  await page.goto(page1);
  await page.waitForTimeout(300);
  const video = page.video()!;
  expect(await video.path()).toContain(info.outputPath('videos'));
  await page.close();
  await video.saveAs(info.outputPath('copy', 'mine.webm'));
  await context.close();
  const size = fs.statSync(info.outputPath('copy', 'mine.webm')).size;
  expect(size).toBeGreaterThan(500);
  expect(fs.statSync(await video.path()).size).toBe(size);
  await video.delete();
  expect(fs.existsSync(await video.path())).toBe(false);
});
