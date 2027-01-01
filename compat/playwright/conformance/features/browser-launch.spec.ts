import { expect, test } from '@playwright/test';
import { chromium } from '@playwright/test';
test('browser-launch', async () => {
  const b = await chromium.launch();
  const p = await b.newPage();
  await p.setContent('<b>q</b>');
  expect(await p.textContent('b')).toBe('q');
  await b.close();
});
