import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test, expect } from '@playwright/test';
import { packedTitle } from './support/packed-title';

// A file that Node has to go on with begins anew there, and nothing else in the results tells.
const log = () => join(test.info().project.outputDir, 'node-helpers-starts.txt');

test.beforeAll(() => {
  mkdirSync(test.info().project.outputDir, { recursive: true });
  appendFileSync(log(), 'start ');
});

test('gives its page to a helper that needs Node, without beginning anew', async ({ page }) => {
  await page.setContent('<title>Shop</title>');
  expect(await packedTitle({ page })).toEqual([[31, 139], [31, 139], 'Shop']);
  expect(readFileSync(log(), 'utf8')).toBe('start ');
});
