import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { _electron as electron, expect, test as base } from '@playwright/test';
import type { ElectronApplication, Page } from '@playwright/test';

// What each action does is not judged here, as that is what the tools could see wrong: compare.mjs reads it from what the app wrote.
const APP = join(__dirname, 'example/app');
const test = base.extend<{ app: ElectronApplication; page: Page }>({
  app: async ({}, use) => {
    const app = await electron.launch({ args: [APP] });
    await use(app);
    await app.close();
  },
  page: async ({ app }, use) => {
    const page = await app.firstWindow();
    await page.goto(pathToFileURL(join(APP, 'effects.html')).href);
    await use(page);
  },
});
// Longer than Chromium takes to scroll smoothly.
const settle = (page: Page) => page.waitForTimeout(500);

const actions: Record<string, (page: Page, app: ElectronApplication) => Promise<unknown>> = {
  click: (page) => page.getByRole('button', { name: 'Press' }).click(),
  'double click': (page) => page.getByRole('button', { name: 'Press' }).dblclick(),
  'right click': (page) => page.getByRole('button', { name: 'Press' }).click({ button: 'right' }),
  check: (page) => page.getByLabel('Box').click(),
  key: (page) => page.getByPlaceholder('Field').press('x'),
  'key with Shift': (page) => page.getByPlaceholder('Field').press('Shift+ArrowLeft'),
  type: (page) => page.getByPlaceholder('Field').pressSequentially('ab c'),
  fill: (page) => page.getByPlaceholder('Field').fill('Paint'),
  scroll: async (page) => {
    await page.locator('#list').hover();
    await page.mouse.wheel(0, 150);
    await settle(page);
  },
  menu: (_, app) => app.evaluate(({ Menu }) => Menu.getApplicationMenu()!.getMenuItemById('clear')!.click()),
  drag: (page) => page.locator('#card').dragTo(page.locator('#tray')),
};

for (const [name, act] of Object.entries(actions)) {
  for (const times of [1, 2]) {
    test(`${name}, ${times === 1 ? 'once' : 'twice'}`, async ({ app, page }) => {
      await expect(page).toHaveTitle('Effects');
      for (let time = 0; time < times; time++) await act(page, app);
    });
  }
}
