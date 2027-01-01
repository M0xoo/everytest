import { expect, test } from '@playwright/test';

test('pages and contexts hear the same event in this order', async ({ page, context }) => {
  await page.goto('/network');
  const told: string[] = [];
  page.on('request', () => told.push('page: request'));
  context.on('request', () => told.push('context: request'));
  page.on('response', () => told.push('page: response'));
  context.on('response', () => told.push('context: response'));
  page.on('console', () => told.push('page: console'));
  context.on('console', () => told.push('context: console'));
  await page.evaluate(() => fetch('/api/echo').then((response) => response.text()));
  await expect.poll(() => told.length).toBe(4);
  await page.evaluate(() => console.log('hello'));
  await expect.poll(() => told.length).toBe(6);
  expect(told).toEqual(['context: request', 'page: request', 'context: response', 'page: response', 'page: console', 'context: console']);
});

test('a context is not closed with one of its pages', async ({ context }) => {
  let isClosed = false;
  context.on('close', () => (isClosed = true));
  const page = await context.newPage();
  await page.close();
  expect(isClosed).toBe(false);
});
