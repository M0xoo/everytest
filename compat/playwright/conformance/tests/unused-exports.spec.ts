import { _android, _baseTest, _electron, chromium, expect, firefox, selectors, test, webkit } from '@playwright/test';

test('a file may import what it does not use', () => {
  expect([_android, _baseTest, _electron, chromium, firefox, selectors, webkit].every(Boolean)).toBe(true);
});
