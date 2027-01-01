import { appendFileSync, mkdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test, expect } from '@playwright/test';
import { price } from './support/price';

// A file that Node has to go on with begins anew there, and nothing else in the results tells.
const log = () => join(test.info().project.outputDir, 'node-numbers-starts.txt');

test.beforeAll(() => {
  mkdirSync(test.info().project.outputDir, { recursive: true });
  appendFileSync(log(), 'start ');
});

test('makes numbers of what lives in Node, without beginning anew', () => {
  expect([Number(price), +price, -price, `${price}`]).toEqual([5.5, 5.5, -5.5, '5.5']);
  expect(readFileSync(log(), 'utf8')).toBe('start ');
});
