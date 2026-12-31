import { expect, test } from '@playwright/test';
const script = `onmessage = async ({ data: { size, headers } }) => {
  try {
    const answer = await fetch('https://sync.example.test/up', { method: 'POST', headers, body: size ? new Uint8Array(size).fill(200) : 'text' });
    postMessage({ status: answer.status, said: await answer.json() });
  } catch (error) { postMessage({ error: String(error) }); }
}`;
for (const inWorker of [true, false]) for (const size of [0, 1000, 100_000, 3_000_000]) for (const own of [false, true]) {
  test(`${inWorker ? 'worker' : 'page'} ${size} ${own ? 'with' : 'without'} headers`, async ({ page }) => {
    test.setTimeout(8000);
    const seen: string[] = [];
    await page.context().route('https://sync.example.test/**', async (route) => {
      const request = route.request();
      let body = 'none';
      try { body = String(request.postDataBuffer()?.length); } catch (error) { body = String(error); }
      seen.push(`${request.method()} ${body}`);
      await route.fulfill({ json: { status: 'ok' } });
    });
    await page.goto('/');
    const said = await page.evaluate(async ({ script, inWorker, size, headers }) => {
      const told = new Promise((resolve) => setTimeout(() => resolve('nothing after 4 s'), 4000));
      if (!inWorker) {
        const run = new Function('data', 'postMessage', `let onmessage; ${script}; return onmessage({ data });`);
        return Promise.race([told, new Promise((resolve) => run({ size, headers }, resolve))]);
      }
      const worker = new Worker(URL.createObjectURL(new Blob([script])));
      const answer = new Promise((resolve) => (worker.onmessage = ({ data }) => resolve(data)));
      worker.postMessage({ size, headers });
      return Promise.race([told, answer]);
    }, { script, inWorker, size, headers: own ? { 'Content-Type': 'application/encrypted-file', 'X-Token': 'a' } : {} });
    console.log(`PROBE ${JSON.stringify(said)} seen ${JSON.stringify(seen)}`);
    expect(said).toEqual({ status: 200, said: { status: 'ok' } });
  });
}
