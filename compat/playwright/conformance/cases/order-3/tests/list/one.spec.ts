import { test } from '@playwright/test';

let count = 0;

// Node runs this file, as the comma is not translated.
test('list/one', () => {
  void (count++, count++);
});
