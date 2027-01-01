import { gunzipSync, gzipSync } from 'node:zlib';
import { expect, test } from '@playwright/test';

test('first: a module that only Node has', () => {
  expect(gunzipSync(gzipSync('first')).toString()).toBe('first');
});
