import { gunzipSync, gzipSync } from 'node:zlib';
import { expect, test } from '@playwright/test';

test('second: a module that only Node has', () => {
  expect(gunzipSync(gzipSync('second')).toString()).toBe('second');
});
