import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

test('is visible', async () => {
  const app = await electron.launch({ args: [join(__dirname, 'example/app')] });
  const window = await app.firstWindow();
  const own = await app.browserWindow(window);
  const is = await own.evaluate((own) => {
    const now = globalThis as any;
    now.NOTE('ASKED');
    return own.isVisible();
  });
  await new Promise((resolve) => setTimeout(resolve, 1500));
  const log = await own.evaluate((own) => `${(globalThis as any).LOG.join(' | ')} | END ${own.isVisible()}`);
  console.log(`SAW ${is} ${log}`);
  await app.close();
});
