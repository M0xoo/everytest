import { test, expect } from '@playwright/test';

test('where a file is', () => {
  expect(import.meta.url).toMatch(/^file:.*place\.spec\.mjs$/);
  expect(new URL('.', import.meta.url).pathname).toMatch(/tests\/$/);
});
