import { expect, test } from '@playwright/test';

test('begins when the server answers without an error', async ({ request }) => {
  expect((await request.get('/')).status()).toBe(200);
});
