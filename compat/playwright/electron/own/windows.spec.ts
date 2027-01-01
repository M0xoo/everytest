import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

test('a window that macOS takes away comes back, and one that the app hides stays away', async () => {
  test.skip(process.platform !== 'darwin', 'only macOS does that');
  const app = await electron.launch({ args: [join(__dirname, '../example/app')] });
  await app.firstWindow();
  const seen = await app.evaluate(async ({ BrowserWindow }) => {
    const { hide, isVisible } = BrowserWindow.prototype;
    const [taken, hidden, later] = [new BrowserWindow(), new BrowserWindow(), new BrowserWindow({ show: false })];
    const look = () => [taken, hidden, later].map((window) => isVisible.call(window));
    const wait = (time: number) => new Promise((resolve) => setTimeout(resolve, time));
    await wait(0);
    for (const time of [0, 100, 200]) {
      hide.call(taken);
      await wait(time);
    }
    hidden.hide();
    await wait(1500);
    const before = look();
    later.show();
    hide.call(later);
    await wait(1500);
    const after = look();
    // It is taken away when nobody looks any more before its time is up.
    const last = new BrowserWindow({ show: false });
    last.showInactive();
    const end = Date.now() + 1000;
    await wait(900);
    hide.call(last);
    while (Date.now() < end + 50);
    await wait(100);
    return { before, after, last: isVisible.call(last) };
  });
  expect(seen).toEqual({ before: [true, false, false], after: [true, false, true], last: true });
  await app.close();
});
