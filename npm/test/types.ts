// What an editor must understand, and what it must reject. Only type-checked, never run.
import { defineConfig, devices, expect, test, type Locator } from 'everytest';

declare module 'everytest' {
  interface Plugins {
    database: { query(sql: string): Promise<{ name: string }[]> };
  }
}

test.use({ viewport: { width: 400, height: 700 }, terminalOptions: { columns: 100, env: { TERM: null } } });

test('a page', async ({ page, request }) => {
  await page.goto('/');
  const name: Locator = page.getByLabel('Name');
  await expect(name).toHaveValue('Ada', { timeout: 100 });
  await expect(name).not.toBeVisible();
  await expect.poll(() => 1).toBe(1);
  await expect.soft(name).toBeVisible();
  expect((await request.get('/')).ok()).toBe(true);
  expect([1, 2]).toHaveLength(2);
  const anything: any = 1;
  expect(anything).toBe(1);
  // @ts-expect-error a page has no such thing
  await page.submit('Ada');
});

test('a terminal', async ({ terminal }) => {
  await terminal.run(['echo', 'Ada'], { cwd: '/' });
  await expect(terminal.getByText(/ada/i).first()).toHaveStyle({ color: 'green', bold: true });
  await expect(terminal).toHaveExitCode(0);
  await expect.soft(terminal.row(-1)).not.toContainText('error');
  const code: number = await terminal.waitForExit();
  expect(code).toBe(0);
  // @ts-expect-error a terminal does not end with a text
  await expect(terminal).toHaveExitCode('0');
});

test('phones', async ({ android, ios }) => {
  await android.getByRole('textbox', { name: 'Address' }).fill('me@studio');
  await expect(android.getByText('Saved')).toBeVisible();
  await ios.launch({ clear: true });
  await expect(ios.getByRole('switch')).toBeChecked();
});

test('a plugin of our own', async ({ database }) => {
  expect(await database.query('select 1')).toEqual([{ name: 'Ada' }]);
});

const signedIn = test.extend<{ user: string }>({
  user: async ({ terminal }, use) => use(await terminal.text()),
});
signedIn('a fixture', async ({ user, page }) => {
  await page.getByText(user).click();
});

export default defineConfig({
  testDir: 'tests',
  use: { baseURL: 'http://localhost', androidOptions: { app: 'app.apk', devices: 3 }, iosOptions: { device: 'iPad mini' } },
  projects: [{ name: 'phone', use: { ...devices['iPhone 15'] } }],
});
