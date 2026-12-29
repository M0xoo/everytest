import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

test('an app that is closed ends by itself, and is not waited for in vain', async () => {
  const app = await electron.launch({ args: [join(__dirname, '../example/app')] });
  const window = await app.firstWindow();
  // macOS holds only apps whose window got another size.
  await (await app.browserWindow(window)).evaluate((own) => own.setSize(500, 400));
  await expect.poll(() => window.evaluate(() => innerWidth)).toBe(500);
  const start = Date.now();
  await app.close();
  expect(Date.now() - start).toBeLessThan(5_000);
});

test('an app has the time it needs for what it does last', async ({}, testInfo) => {
  const file = testInfo.outputPath('last.txt');
  const app = await electron.launch({ args: [join(__dirname, '../example/app')] });
  await app.firstWindow();
  await app.evaluate(({ app }, file) => {
    app.once('before-quit', (event) => {
      event.preventDefault();
      setTimeout(() => {
        process.getBuiltinModule('fs').writeFileSync(file, 'saved');
        app.quit();
      }, 3_000);
    });
  }, file);
  await app.close();
  expect(readFileSync(file, 'utf8')).toBe('saved');
});
