import { expect, test } from '@playwright/test';
test('storage-state', async ({ browser }) => {
  const c = await browser.newContext({
    storageState: {
      cookies: [
        {
          name: 'a',
          value: 'b',
          domain: 'x.test',
          path: '/',
          expires: -1,
          httpOnly: false,
          secure: false,
          sameSite: 'Lax',
        },
      ],
      origins: [],
    },
  });
  expect((await c.cookies())[0].value).toBe('b');
  await c.close();
});
