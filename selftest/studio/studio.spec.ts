import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test as base, expect } from 'everytest';

const everytest = path.resolve(process.env.EVERYTEST_UNDER_TEST ?? '');

/** Studio with a project of its own, which runs its tests with the build to test. */
const test = base.extend<{ project: string; home: string }>({
  project: async ({}, use, info) => {
    if (!process.env.EVERYTEST_UNDER_TEST) throw new Error('EVERYTEST_UNDER_TEST has to be the path of the build to test');
    const project = info.outputPath('project');
    // EveryTest leaves there what an earlier run made.
    fs.rmSync(project, { recursive: true, force: true });
    fs.cpSync(path.join(__dirname, 'inner'), project, { recursive: true });
    await use(project);
  },
  // Studio notes there which folders were open. A longer path is too long for the sockets of kept tests.
  home: async ({}, use) => {
    const home = fs.mkdtempSync('/tmp/studio-');
    await use(home);
    execFileSync(everytest, ['stop'], { env: { ...process.env, XDG_CACHE_HOME: home } });
    fs.rmSync(home, { recursive: true });
  },
  desktopOptions: async ({ project, home }, use) => {
    await use({
      app: path.join(__dirname, '../../studio/target/EveryTest Studio.app'),
      args: [project],
      env: {
        EVERYTEST: everytest,
        HOME: home,
        // Its sessions as well, so that stopping them stops no others.
        XDG_CACHE_HOME: home,
        PLAYWRIGHT_BROWSERS_PATH: process.env.PLAYWRIGHT_BROWSERS_PATH ?? path.join(os.homedir(), 'Library/Caches/ms-playwright'),
      },
    });
  },
});

/** Runs a file of the project from the command line. */
const check = (project: string, home: string, file: string) => {
  const ran = spawnSync(everytest, ['check', '--no-session', '--record=true', file], {
    cwd: project,
    env: { ...process.env, HOME: home, XDG_CACHE_HOME: home },
    encoding: 'utf8',
  });
  expect(fs.existsSync(path.join(project, '.everytest/runs')), ran.stdout + ran.stderr).toBe(true);
};

const run = (desktop) => desktop.getByRole('button', { name: 'Run', exact: true });
const earlier = (desktop) => desktop.getByRole('list', { name: 'Earlier runs' });

test('shows a run while it goes on', async ({ desktop, project }) => {
  await desktop.getByText('goes on when told').click();
  await run(desktop).click();
  await expect(desktop.getByRole('button', { name: 'See “Waiting”' })).toBeVisible();
  await expect(desktop.getByRole('button', { name: 'Stop' })).toBeVisible();
  await expect(desktop.getByText('1 passed')).toBeHidden();
  fs.writeFileSync(path.join(project, 'go'), '');
  await expect(desktop.getByText('1 passed')).toBeVisible();
  await expect(desktop.getByRole('button', { name: 'Stop' })).toBeHidden();
});

test('shows how it was at every step', async ({ desktop }) => {
  await desktop.getByText('says two things').click();
  await run(desktop).click();
  await expect(desktop.getByText('1 passed')).toBeVisible();
  await expect(desktop.getByText('Hello Ada', { exact: true })).toBeVisible();
  await desktop.getByRole('button', { name: 'See “Name?”' }).click();
  await expect(desktop.getByText('Name?', { exact: true })).toBeVisible();
  await desktop.press('ArrowRight');
  await desktop.press('ArrowRight');
  await expect(desktop.getByText('Hello Ada', { exact: true })).toBeVisible();
  await desktop.press('ArrowLeft');
  await desktop.press('ArrowLeft');
  await expect(desktop.getByText('Name?', { exact: true })).toBeVisible();
});

test('says which tests and which steps failed', async ({ desktop, project }) => {
  fs.writeFileSync(path.join(project, 'go'), '');
  await desktop.getByRole('button', { name: 'Run all tests' }).click();
  await expect(desktop.getByText('3 passed')).toBeVisible();
  await expect(desktop.getByText('2 failed')).toBeVisible();
  await expect(desktop.getByText('has a title, passed')).toBeVisible();
  await desktop.getByText('is kept, failed').click();
  const said = 'No button is called “Safe”. The closest is the button “Save”.';
  await expect(desktop.getByText(said)).toBeVisible();
  await desktop.getByRole('tab', { name: 'Code' }).click();
  await expect(desktop.getByText(said)).toBeVisible();
  await expect(desktop.getByRole('button', { name: "await page.getByRole('button', { name: 'Safe' }).click();" })).toBeVisible();
});

test('mends a test and carries on', async ({ desktop, project }) => {
  await desktop.getByText('is kept').click();
  await run(desktop).click();
  await expect(desktop.getByRole('button', { name: 'Carry on' })).toBeVisible();
  await desktop.getByRole('button', { name: 'Use “Save”' }).click();
  await expect(desktop.getByText('1 passed')).toBeVisible();
  await expect(desktop.getByRole('button', { name: 'See “Kept”' })).toBeVisible();
  expect(fs.readFileSync(path.join(project, 'article.spec.ts'), 'utf8')).toContain("{ name: 'Save' }");
});

test('carries on with the program that still runs', async ({ desktop, project }) => {
  await desktop.getByText('asks for a name').click();
  await run(desktop).click();
  await expect(desktop.getByRole('button', { name: 'Carry on' })).toBeVisible();
  const screen = desktop.getByText(/^I am \d+/);
  const before = await screen.textContent();
  expect(before).toContain('Hello Ada');
  const file = path.join(project, 'export.spec.ts');
  fs.writeFileSync(file, fs.readFileSync(file, 'utf8').replace('Hallo', 'Hello'));
  await desktop.getByRole('button', { name: 'Carry on' }).click();
  await expect(desktop.getByRole('button', { name: 'See “Hello Ada”' })).toBeVisible();
  await expect(desktop.getByText("terminal.getByText('Goodbye')")).toBeVisible();
  expect(await screen.textContent()).toBe(before);
});

test('opens a run from the command line, as the files were then', async ({ desktop, project, home }) => {
  check(project, home, 'article.spec.ts');
  const file = path.join(project, 'article.spec.ts');
  fs.writeFileSync(file, fs.readFileSync(file, 'utf8').replace("'Safe'", "'Save'"));
  await desktop.getByRole('button', { name: 'No results. Earlier runs' }).click();
  await earlier(desktop).getByText('is kept failed').click();
  await desktop.getByText('is kept, failed').click();
  await expect(desktop.getByText('No button is called “Safe”. The closest is the button “Save”.')).toBeVisible();
  await expect(desktop.getByRole('button', { name: 'Use “Save”' })).toBeHidden();
  await desktop.getByRole('tab', { name: 'Code' }).click();
  await expect(desktop.getByRole('button', { name: "await page.getByRole('button', { name: 'Safe' }).click();" })).toBeVisible();
  await desktop.getByRole('button', { name: 'Back to now' }).click();
  await expect(desktop.getByText('is kept, failed')).toBeHidden();
  await run(desktop).click();
  await expect(desktop.getByText('1 passed')).toBeVisible();
});

test('steps through an earlier run', async ({ desktop }) => {
  await desktop.getByText('says two things').click();
  await run(desktop).click();
  await expect(desktop.getByText('1 passed')).toBeVisible();
  await desktop.getByText('has a title').click();
  await run(desktop).click();
  await expect(desktop.getByText('has a title, passed')).toBeVisible();
  await desktop.getByRole('button', { name: 'Earlier runs' }).click();
  await earlier(desktop).getByText('1 passed').last().click();
  await expect(desktop.getByRole('button', { name: 'Back to now' })).toBeVisible();
  await expect(desktop.getByText('Hello Ada', { exact: true })).toBeVisible();
  await desktop.getByRole('button', { name: 'See “Name?”' }).click();
  await expect(desktop.getByText('Name?', { exact: true })).toBeVisible();
  await desktop.press('ArrowRight');
  await desktop.press('ArrowRight');
  await expect(desktop.getByText('Hello Ada', { exact: true })).toBeVisible();
});

test('says which earlier runs are damaged', async ({ desktop, project, home }) => {
  check(project, home, 'article.spec.ts');
  const runs = path.join(project, '.everytest/runs');
  const [damaged] = fs.readdirSync(runs).filter((name) => /^\d/.test(name));
  fs.writeFileSync(path.join(runs, damaged, 'events.jsonl'), 'no events\n');
  await desktop.getByRole('button', { name: 'Earlier runs' }).click();
  await expect(earlier(desktop).getByText('Cannot be opened, Its file is damaged')).toBeVisible();
});
