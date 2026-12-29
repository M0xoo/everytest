import { expect, test } from '@playwright/test';

const port = process.env.CHOSEN_PORT;

test('knows what the server said', async ({ request }) => {
  expect(process.env.CHOSEN_PORT).toMatch(/^\d+$/);
  expect(port).toBe(process.env.CHOSEN_PORT);
  expect(await (await request.get('/')).text()).toBe('hello from the config');
});
