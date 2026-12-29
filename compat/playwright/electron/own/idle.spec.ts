import { join } from 'node:path';
import { _electron as electron, test } from '@playwright/test';

test('answers at once also when the app is idle', async () => {
  test.setTimeout(240_000);
  const app = await electron.launch({ args: [join(__dirname, '../example/app')] });
  await app.firstWindow();
  for (const [idle, times] of [[0, 400], [30, 200], [300, 100], [3000, 15], [20000, 2]]) {
    const took: number[] = [];
    for (let i = 0; i < times; i++) {
      await new Promise((resolve) => setTimeout(resolve, idle));
      const start = Date.now();
      await app.evaluate(() => 1);
      took.push(Date.now() - start);
    }
    took.sort((a, b) => a - b);
    console.log(`IDLE ${idle} ms, ${times} times: median ${took[times >> 1]}, most ${took.at(-1)} ms`);
  }
  await app.close();
});
