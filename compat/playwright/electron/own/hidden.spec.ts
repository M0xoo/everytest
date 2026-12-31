import { join } from 'node:path';
import { _electron as electron, expect, test } from '@playwright/test';

test('a button in a window that is not shown is clicked', async () => {
  const app = await electron.launch({ args: [join(__dirname, '../example/app')] });
  await app.firstWindow();
  await app.evaluate(({ BrowserWindow }) => {
    const html = '<button onclick="this.textContent = \'Paid\'">Pay</button>';
    void new BrowserWindow({ show: false }).loadURL(`data:text/html,${encodeURIComponent(html)}`);
  });
  await expect.poll(() => app.windows().length).toBe(2);
  const page = app.windows()[1];
  await page.getByRole('button', { name: 'Pay' }).click({ timeout: 5000 });
  await expect(page.getByRole('button')).toHaveText('Paid');
  await app.close();
});
