import { test } from '@playwright/test';

test('signs in', () => {
  if (process.env.SETUP_FAILS) throw new Error('no');
});
