// The team's runs in Studio's window, from a server as a team has it.
import { cpSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { type Person, enter, expect, test as base } from '../server/team';

const everytest = path.resolve(process.env.EVERYTEST_UNDER_TEST ?? '');

interface Harbour {
  folder: string;
  ada: Person;
  /** Runs a file of the project as its CI does. */
  check(file: string): Promise<string>;
}

const test = base.extend<{ harbour: Harbour }>({
  harbour: async ({ server, person, request, terminal }, use, info) => {
    const folder = info.outputPath('project');
    rmSync(folder, { recursive: true, force: true });
    cpSync(path.join(__dirname, 'inner'), folder, { recursive: true });
    const name = `ada-${info.testId}`;
    const ada = await enter(server, person, request, name);
    expect(await ada.ask('POST', `/accounts/${ada.account}/projects`, { id: 'harbour' })).toMatchObject({ status: 200 });
    const made = await ada.ask('POST', `/accounts/${ada.account}/keys`, { name: 'CI', project: 'harbour' });
    expect(made.status).toBe(200);
    const env = { CI: '1', EVERYTEST_KEY: made.body.key, EVERYTEST_SERVER: server.address, XDG_CACHE_HOME: info.outputPath('cache') };
    await use({
      folder,
      ada: person(name),
      async check(file) {
        const { stdout, stderr } = await terminal.exec([everytest, 'check', '--no-session', file], { cwd: folder, env });
        expect(stderr).toContain('This run: ');
        return stdout;
      },
    });
  },
  desktopOptions: async ({ harbour }, use) => {
    await use({
      app: path.join(__dirname, '../../studio/target/EveryTest Studio.app'),
      args: [harbour.folder],
      env: {
        ...harbour.ada.env,
        EVERYTEST: everytest,
        PLAYWRIGHT_BROWSERS_PATH: process.env.PLAYWRIGHT_BROWSERS_PATH ?? path.join(os.homedir(), 'Library/Caches/ms-playwright'),
      },
    });
  },
});

const SAID = 'No button is called “Safe”. The closest is the button “Save”.';

test('says what failed in a run of the team, and opens it there', async ({ harbour, desktop }) => {
  expect(await harbour.check('article.spec.ts')).toContain('1 failed');
  await desktop.getByRole('checkbox', { name: 'Team' }).click();
  await desktop.getByText(/^Run 1, 1 fails, harbour/).click();
  await expect(desktop.getByText(SAID)).toBeVisible();
  await expect(desktop.getByRole('button', { name: 'is kept, failed' })).toBeVisible();
  await desktop.getByRole('button', { name: 'Open run' }).click();
  await expect(desktop.getByText('has a title, passed')).toBeVisible();
  await expect(desktop.getByText(SAID)).toBeVisible();
  await desktop.getByRole('button', { name: 'Back to the team' }).click();
  await desktop.getByRole('checkbox', { name: /^To fix/ }).click();
  await expect(desktop.getByText(/Safe.* is kept, harbour$/)).toBeVisible();
});

test('shows a run of the team while it goes on', async ({ harbour, desktop }) => {
  await desktop.getByRole('checkbox', { name: 'Team' }).click();
  const run = harbour.check('export.spec.ts:3');
  await desktop.getByText(/^Run 1, .*, harbour/).click();
  await expect(desktop.getByText('Nothing failed so far.')).toBeVisible();
  writeFileSync(path.join(harbour.folder, 'go'), '');
  expect(await run).toContain('1 passed');
  await expect(desktop.getByText('The test passed.')).toBeVisible();
});
