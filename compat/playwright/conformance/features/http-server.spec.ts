import { expect, test } from '@playwright/test';
import http from 'http';
test('http-server', async ({ page }) => {
  const s = http.createServer((q, r) => r.end('path ' + q.url));
  await new Promise<void>((ok) => s.listen(0, ok));
  await page.goto(`http://localhost:${(s.address() as any).port}/a`);
  await expect(page.locator('body')).toHaveText('path /a');
  s.close();
});
