import { expect, test } from '@playwright/test';
test('har', async ({ browser }, info) => {
  const c = await browser.newContext({ recordHar: { path: info.outputPath('a.har') } });
  const p = await c.newPage();
  await p.goto('data:text/html,hi');
  await c.close();
});
