import { chromium, test } from '@playwright/test';

test('kept', async ({}, testInfo) => {
  test.setTimeout(120_000);
  const took: number[] = [];
  for (const headless of [true, true, false, false]) {
    const context = await chromium.launchPersistentContext(testInfo.outputPath('profile'), { channel: 'chrome', headless });
    const page = context.pages()[0] ?? (await context.newPage());
    await page.goto('data:text/html,<h1>Tea</h1>');
    await page.setViewportSize({ width: 500, height: 400 });
    const start = Date.now();
    await context.close();
    took.push(Date.now() - start);
  }
  console.log(`KEPT ${took.join(' ')} ms (headless twice, then with a window twice)`);
});
