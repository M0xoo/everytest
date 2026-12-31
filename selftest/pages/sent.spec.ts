// The whole way, on the real server: the command of the first page sends a run, and its pages show what happened in it.
import { rmSync } from 'node:fs';
import { dirname } from 'node:path';
import { Project } from '../project';
import { looksGood } from './looks';
import { expect, test as base, title } from './people';

const test = base.extend<{ project: Project }>({
  project: async ({ terminal }, use) => {
    const project = new Project(terminal);
    for (const name of ['CI', 'GITHUB_ACTIONS', 'GITLAB_CI', 'CLAUDECODE', 'CURSOR_AGENT', 'GEMINI_CLI', 'GITHUB_ACTOR']) project.env[name] = null;
    await use(project);
    await project.run([process.env.EVERYTEST_UNDER_TEST!, 'stop', '--all']);
    rmSync(project.directory, { recursive: true, force: true });
  },
});

const SHOP = `import { test, expect } from 'everytest';
test('opens', async ({ page }) => { await page.setContent('<h1>Shop</h1>'); await expect(page.getByRole('heading')).toHaveText('Shop'); });
for (const name of ['pays', 'pays with a card']) test(name, async ({ page }) => {
  await page.setContent('<h1>Check out</h1><button>Place your order</button>');
  await page.getByRole('button', { name: 'Place order' }).click({ timeout: 500 });
});
test('counts', async ({ page }) => {
  await page.setContent('<output>4</output>');
  await expect(page.getByRole('status')).toHaveText('5', { timeout: 500 });
});
`;

test('the command of the first page sends a run, and every test that failed has a replay', async ({ visit, server, project }) => {
  const page = await visit('sent-ada', '/');
  await page.getByRole('textbox').fill('shop-web');
  await page.getByRole('button', { name: 'Make its key' }).click();
  const command = page.locator('.sends code');
  await expect(command).toHaveText(/EVERYTEST_KEY=everytest_key_[\w-]+ /);

  // As somebody pastes it.
  project.write({ 'shop.spec.ts': SHOP });
  const { exitCode, stderr } = await project.run(['sh', '-c', (await command.textContent())!], { PATH: `${dirname(process.env.EVERYTEST_UNDER_TEST!)}:${process.env.PATH}` });
  expect(exitCode, stderr).toBe(1);
  const address = /This run: (\S+)/.exec(stderr)?.[1];
  expect(address, stderr).toBeTruthy();

  // The first page has waited for it.
  await expect(title(page)).toHaveText('shop-web', { timeout: 20_000 });
  const row = page.locator('.runs li');
  await expect(row).toContainText(/3 failed.*1 passed/, { timeout: 20_000 });
  await looksGood(page, 'sent-runs');
  await row.getByRole('link').click();
  await expect(page).toHaveURL(address!);

  const failed = page.getByRole('navigation', { name: 'Tests' }).locator('a.bad');
  await expect(failed).toHaveCount(3);
  const said: string[] = [];
  for (let at = 0; at < 3; at++) {
    await failed.nth(at).click();
    await expect(title(page)).toHaveText((await failed.nth(at).locator('.name').textContent())!);
    await expect(page.locator('.steps .bad')).toHaveCount(1);
    await expect.poll(() => page.locator('.shot img').evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0);
    said.push((await page.locator('.why p').textContent())!.replace(/ shop\.spec\.ts:\d+$/, ''));
  }
  const lost = 'No button is called “Place order”. The closest is the button “Place your order”.';
  expect(said).toEqual([lost, lost, 'Expected “5”, got “4”.']);
  await looksGood(page, 'sent-run');
});
