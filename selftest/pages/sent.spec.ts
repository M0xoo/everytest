// The whole way, on the real server: the command of the first page sends a run, and its pages show what happened in it.
import { rmSync } from 'node:fs';
import { dirname } from 'node:path';
import { Project } from '../project';
import { looksGood } from './looks';
import { expect, makeKey, makeProject, test as base, title } from './people';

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
  await page.setContent('<h1>Check out</h1><button>Pay now</button>');
  await page.getByRole('button', { name: 'Place order' }).click({ timeout: 500 });
});
test('counts', async ({ page }) => {
  await page.setContent('<output>4</output>');
  await expect(page.getByRole('status')).toHaveText('5', { timeout: 500 });
});
`;

test('the command of the first page sends a run, and every test that failed has a replay', async ({ visit, server, project }) => {
  const page = await visit('sent-ada', '/sent-ada/keys');
  await makeProject(page, 'shop-web');
  const key = await makeKey(page, 'nightly');
  await page.goto(`${server.address}/`);
  const command = (await page.locator('.todo code').first().textContent())!;
  expect(command).toContain(`EVERYTEST_SERVER=${server.address} `);

  // As somebody pastes it, with their key.
  project.write({ 'shop.spec.ts': SHOP });
  const { exitCode, stderr } = await project.run(['sh', '-c', command.replace('everytest_key_…', key)], { PATH: `${dirname(process.env.EVERYTEST_UNDER_TEST!)}:${process.env.PATH}` });
  expect(exitCode, stderr).toBe(1);
  const address = /This run: (\S+)/.exec(stderr)?.[1];
  expect(address, stderr).toBeTruthy();

  // The first page has waited for it.
  await expect(title(page)).toHaveText('2 things to fix', { timeout: 20_000 });
  await expect(page.getByText('3 of 4 tests fail, for 2 reasons.')).toBeVisible();
  const item = page.locator('.item').filter({ hasText: 'Place order' });
  const first = (await item.locator('h2').textContent())!;
  expect(first).toMatch(/^Step \d looks for the button “Place order”\. The closest is “Pay now”\.$/);
  await expect(item).toContainText('2 tests stop here');
  await expect.poll(() => item.locator('img').evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0);
  await expect(page.locator('.item').filter({ hasText: 'counts' }).locator('h2')).toHaveText('Step 2 expects “5”. It got “4”.');
  await looksGood(page, 'sent-fixes');

  await page.goto(address!);
  await expect(title(page)).toHaveText(first);
  const failed = page.locator('.lane .bad');
  await expect(failed).toHaveCount(3);
  for (let at = 0; at < 3; at++) {
    await failed.nth(at).click();
    await expect(page.locator('.steps .bad')).toHaveCount(1);
    await expect.poll(() => page.locator('.screen img').evaluate((image: HTMLImageElement) => image.naturalWidth)).toBeGreaterThan(0);
    const again = (await page.locator('.agent').textContent())!.trim().split('\n').at(-1)!;
    expect(again).toMatch(/^everytest check shop\.spec\.ts:\d+$/);
  }
  await looksGood(page, 'sent-run');
});
