import { appendFileSync } from 'node:fs';
import { test } from '@playwright/test';
for (let n = 0; n < 200; n++) test(`load ${n}`, async ({ browser }) => {
  for (let i = 0; i < 2; i++) {
    const context = await browser.newContext({ baseURL: 'http://127.0.0.1:4199' });
    const page = await context.newPage();
    const failed: string[] = [];
    page.on('requestfailed', request => failed.push(`${request.url()} ${request.failure()?.errorText}`));
    let said = '';
    try { await page.goto('/'); said = await page.evaluate(() => `${(window as any).ran} ran, bad: ${(window as any).bad}`); } catch (error) { said = String(error).split('\n')[0]; }
    appendFileSync(process.env.SAID!, `${JSON.stringify({ said, failed })}\n`);
    await context.close();
  }
});
