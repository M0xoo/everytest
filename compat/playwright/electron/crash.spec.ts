import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { _electron as electron, test } from '@playwright/test';

const APP = join(__dirname, 'example', process.env.RAW ? 'raw' : 'app');
for (let time = 0; time < 80; time++) {
  test(`goes ${time}`, async () => {
    const app = await electron.launch({ args: process.env.NOSHM ? ['--disable-dev-shm-usage', APP] : [APP] });
    const page = await app.firstWindow();
    if (process.env.SETTLED) await page.waitForLoadState();
    if (process.env.DELAY) await new Promise((done) => setTimeout(done, Number(process.env.DELAY)));
    await page.goto(pathToFileURL(join(APP, 'effects.html')).href);
    await app.close();
  });
}
