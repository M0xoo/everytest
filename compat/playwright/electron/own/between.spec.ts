import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

test('a script runs before or after what the app is doing, never in the middle of it', async () => {
  const app = await electron.launch({ args: [join(__dirname, '../example/app')] });
  await app.firstWindow();
  await app.evaluate(() => {
    const work = () => {
      const now = globalThis as { isHalfDone?: boolean };
      now.isHalfDone = true;
      for (const end = Date.now() + 500; Date.now() < end; );
      now.isHalfDone = false;
    };
    setTimeout(work, 50);
  });
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(await app.evaluate(() => (globalThis as { isHalfDone?: boolean }).isHalfDone)).toBe(false);
  await app.close();
});
