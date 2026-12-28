import { expect, test } from '@playwright/test';
import crypto from 'crypto';
test('crypto', () => {
  expect(crypto.createHash('sha256').update('a').digest('hex')).toMatch(/^ca978112/);
  expect(crypto.randomUUID()).toHaveLength(36);
});
