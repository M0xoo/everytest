import { expect, test } from '@playwright/test';
test('route-websocket', async ({ page }) => {
  await page.routeWebSocket('ws://none.test/', (ws) => {
    ws.onMessage((m) => ws.send('echo ' + m));
  });
  await page.goto('about:blank');
  const got = await page.evaluate(
    () =>
      new Promise((ok) => {
        const w = new WebSocket('ws://none.test/');
        w.onopen = () => w.send('hi');
        w.onmessage = (e) => ok(e.data);
      }),
  );
  expect(got).toBe('echo hi');
});
