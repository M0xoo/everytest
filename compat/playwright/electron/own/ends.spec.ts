import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

test('ends', async () => {
  test.setTimeout(120_000);
  const [took, seen]: [number[], boolean[]] = [[], []];
  for (let time = 0; time < Number(process.env.TIMES); time++) {
    const app = await electron.launch({ args: [join(__dirname, '../example/app'), '--fast'] });
    const window = await app.firstWindow();
    const own = await app.browserWindow(window);
    if (!process.env.NO_SIZE) {
      await own.evaluate((own) => own.setSize(500, 400));
      await expect.poll(() => window.evaluate(() => innerWidth)).toBe(500);
    }
    seen.push(await app.evaluate(({ BrowserWindow }) => BrowserWindow.prototype.isVisible.call(BrowserWindow.getAllWindows()[0])));
    const start = Date.now();
    await app.close();
    took.push(Date.now() - start);
  }
  console.log(`CLOSE ${took.join(' ')} ms, really visible ${seen.join(' ')}`);
});
