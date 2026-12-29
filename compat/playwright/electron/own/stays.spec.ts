import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

for (let round = 0; round < 150; round++) {
  test(`stays ${round}`, async () => {
    const app = await electron.launch({ args: [join(__dirname, '../example/app')] });
    const own = await app.browserWindow(await app.firstWindow());
    await new Promise((resolve) => setTimeout(resolve, 1300));
    expect(await app.evaluate(({ BrowserWindow }) => BrowserWindow.prototype.isVisible.call(BrowserWindow.getAllWindows()[0]))).toBe(true);
    expect(await own.evaluate((own) => own.isFocused())).toBe(true);
    await app.close();
  });
}
