import { test } from '@playwright/test';
import http from 'node:http';

test('how long closing takes', async ({ browser }, info) => {
  test.setTimeout(300_000);
  const server = http.createServer((request, response) => {
    if (request.url === '/moved') return response.writeHead(302, { location: '/data' }).end();
    response.setHeader('content-type', request.url === '/' ? 'text/html' : 'application/json').end(request.url === '/' ? '<p>hello</p>' : '{"a":1}');
  });
  await new Promise<void>((done) => server.listen(0, done));
  const site = `http://localhost:${(server.address() as any).port}`;
  const took: Record<string, number[]> = { nothing: [], recording: [], 'recording, all read long ago': [] };
  for (let i = 0; i < 150; i++) {
    for (const kind of Object.keys(took)) {
      const recordHar = kind === 'nothing' ? undefined : { path: info.outputPath(`${i}.har`) };
      const context = await browser.newContext({ recordHar });
      const page = await context.newPage();
      await page.goto(`${site}/`);
      await page.evaluate(async () => (await fetch('/moved')).text());
      if (kind.includes('long ago')) await page.waitForTimeout(30);
      const start = performance.now();
      await context.close();
      took[kind].push(performance.now() - start);
    }
  }
  for (const [kind, times] of Object.entries(took)) {
    times.sort((a, b) => a - b);
    const mean = times.reduce((sum, time) => sum + time, 0) / times.length;
    console.log(`CLOSE ${kind}: median ${times[75].toFixed(1)}, 90 % ${times[135].toFixed(1)}, most ${times.at(-1)!.toFixed(1)}, mean ${mean.toFixed(1)} ms`);
  }
  server.close();
});
