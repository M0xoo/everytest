// The whole way, on the real server: the command of the first page sends a run, and its pages show what happened in it.
import { existsSync, rmSync, statSync } from 'node:fs';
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

  // The same for an agent, by the address that `Copy link` gives, with all that `Copy for agent` has.
  const [, place, key] = /EVERYTEST_SERVER=(\S+) EVERYTEST_KEY=(\S+)/.exec((await command.textContent())!)!;
  const shown = await project.run([process.env.EVERYTEST_UNDER_TEST!, 'show', `${address}?test=some-test`], { EVERYTEST_SERVER: place, EVERYTEST_KEY: key });
  expect(shown.exitCode, shown.stderr).toBe(0);
  expect(shown.stdout).toContain('4 of 4 tests ran, 3 failed');
  expect(shown.stdout).toMatch(/the closest: .*Place your order/);
  expect(shown.stdout).toMatch(/on the screen then: .*\n(    .*\n)*    .*heading "Check out"/);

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

const LONG = `import { test } from 'everytest';
import { appendFileSync } from 'node:fs';
test('goes on', async ({ page }) => {
  test.setTimeout(120_000);
  for (let at = 0; at < 1000; at++) {
    await page.setContent('<h1>' + at + '</h1>');
    appendFileSync('beats.txt', '.');
    await new Promise(done => setTimeout(done, 100));
  }
});
`;

// One whose tests go on ending tells more than one that waits.
const BUSY = `import { test } from 'everytest';
import { appendFileSync } from 'node:fs';
for (let at = 0; at < 2000; at++) test('short ' + at, async () => {
  appendFileSync('beats.txt', '.');
  await new Promise(done => setTimeout(done, 100));
});
`;

for (const [kind, session, text] of [['quiet', [], LONG], ['quiet', ['--no-session'], LONG], ['busy', [], BUSY], ['busy', ['--no-session'], BUSY]] as const) {
  test(`a run on a computer of somebody ends there when it is stopped on its page, ${kind} ${session}`, async ({ visit, project }) => {
    test.setTimeout(90_000);
    const name = `stops-${kind}-${session.length}`;
    const page = await visit(name, '/');
    await page.getByRole('textbox').fill('shop-web');
    await page.getByRole('button', { name: 'Make its key' }).click();
    const [, place, key] = /EVERYTEST_SERVER=(\S+) EVERYTEST_KEY=(\S+)/.exec((await page.locator('.sends code').textContent())!)!;
    project.write({ 'long.spec.ts': text });
    const going = project.run([process.env.EVERYTEST_UNDER_TEST!, 'check', ...session], { EVERYTEST_SERVER: place, EVERYTEST_KEY: key });
    await page.locator('.runs li a').click({ timeout: 40_000 });
    await expect.poll(() => existsSync(project.at('beats.txt'))).toBe(true);
    await page.getByRole('button', { name: 'Stop' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Stop' }).click();
    await expect(page.locator('.sum')).toContainText('Stopped: somebody stopped it');
    const { exitCode, stderr } = await going;
    expect(exitCode, stderr).toBe(1);
    expect(stderr).toContain('somebody stopped this run on its page');
    // Nothing tests on behind it, once the session heard that nobody waits.
    await new Promise(done => setTimeout(done, 2000));
    const beats = statSync(project.at('beats.txt')).size;
    expect(beats).toBeLessThan(kind === 'busy' ? 2000 : 1000);
    await new Promise(done => setTimeout(done, 1000));
    expect(statSync(project.at('beats.txt')).size).toBe(beats);
    // What it told on its way out has not changed how it stands.
    await page.reload();
    await expect(page.locator('.sum')).toContainText('Stopped: somebody stopped it');
  });
}
