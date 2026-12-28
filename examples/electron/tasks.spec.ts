import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test as base, expect, _electron as electron } from '@playwright/test';
import type { ElectronApplication, Page } from '@playwright/test';

const test = base.extend<{ app: ElectronApplication; window: Page }>({
  app: async ({}, use) => {
    const app = await electron.launch({ args: [join(__dirname, 'app'), '--fast'] });
    await app.firstWindow();
    await use(app);
    await app.close();
  },
  window: async ({ app }, use) => {
    await use(await app.firstWindow());
  },
});

const add = async (window: Page, name: string) => {
  await window.getByPlaceholder('New task').fill(name);
  await window.getByRole('button', { name: 'Add' }).click();
};

test('adds and finishes tasks', async ({ window }) => {
  await expect(window).toHaveTitle('Tasks');
  await add(window, 'Paint the fence');
  await add(window, 'Water the plants');
  await expect(window.getByRole('listitem')).toHaveText(['Paint the fence', 'Water the plants']);
  await window.getByLabel('Paint the fence').check();
  await expect(window.getByLabel('Paint the fence')).toBeChecked();
});

test('asks the main process', async ({ app }) => {
  expect(await app.evaluate(({ app }) => app.getName())).toBe('tasks');
  expect(await app.evaluate(({ app }, unit) => `${app.getVersion()} ${unit}`, 'beta')).toBe('1.2.3 beta');
  expect(await app.evaluate(async () => process.argv.slice(2))).toEqual(['--fast']);
  const paths = await app.evaluateHandle(({ app }) => ({ name: app.name, isReady: app.isReady() }));
  expect(await paths.jsonValue()).toEqual({ name: 'tasks', isReady: true });
  await expect(app.evaluate(() => Promise.reject(new Error('no such luck')))).rejects.toThrow('no such luck');
});

test('looks at the window itself', async ({ app, window }) => {
  const own = await app.browserWindow(window);
  expect(await own.evaluate((own) => own.isVisible())).toBe(true);
  const size = await own.evaluate((own) => {
    own.setSize(500, 400);
    return own.getSize();
  });
  expect(size).toEqual([500, 400]);
  await expect.poll(() => window.evaluate(() => innerWidth)).toBe(500);
});

test('opens a second window', async ({ app, window }) => {
  const opened = app.waitForEvent('window');
  await window.getByRole('button', { name: 'About' }).click();
  const about = await opened;
  await expect(about.getByRole('heading')).toHaveText('Tasks 1.2.3');
  expect(app.windows()).toHaveLength(2);
  await about.close();
  expect(app.windows()).toHaveLength(1);
});

test('answers a native dialog', async ({ app, window }, testInfo) => {
  const file = testInfo.outputPath('tasks.txt');
  await app.evaluate(({ dialog }, filePath) => {
    dialog.showSaveDialog = () => Promise.resolve({ canceled: false, filePath });
  }, file);
  await add(window, 'Paint the fence');
  await window.getByRole('button', { name: 'Export' }).click();
  await expect(window.getByRole('status')).toHaveText('Exported 1 tasks');
  expect(readFileSync(file, 'utf8')).toBe('Paint the fence');
});

test('uses the menu', async ({ app, window }) => {
  await add(window, 'Paint the fence');
  await app.evaluate(({ Menu }) => Menu.getApplicationMenu()!.getMenuItemById('clear')!.click());
  await expect(window.getByRole('listitem')).toHaveCount(0);
});

test('takes a picture', async ({ window }) => {
  await add(window, 'Paint the fence');
  const picture = await window.screenshot();
  expect(picture.subarray(1, 4).toString()).toBe('PNG');
});

test('hears when the app is closed', async ({ app }) => {
  const main = app.process();
  const closed = app.waitForEvent('close');
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].close());
  await closed;
  expect(main.pid).toBeGreaterThan(0);
});
