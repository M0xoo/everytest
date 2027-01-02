// What becomes of the browser of an app when a test is over: `node --test selftest/windows/browser.mjs`. Where the computer is
// busy, a real one stays for many seconds, and keeps its folder now and then for longer than its processes are there.
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

const root = join(import.meta.dirname, '../..');
const everytest = process.env.EVERYTEST_UNDER_TEST ?? join(root, 'target/release/everytest.exe');
const project = mkdtempSync(join(tmpdir(), 'browser-'));
const compiler = join(process.env.WINDIR, 'Microsoft.NET/Framework64/v4.0.30319/csc.exe');
execFileSync(compiler, ['/nologo', '/target:winexe', '/reference:System.Windows.Forms.dll', '/reference:System.Drawing.dll', `/out:${join(project, 'App.exe')}`, join(import.meta.dirname, 'Browser.cs')]);
copyFileSync(join(project, 'App.exe'), join(project, 'msedgewebview2.exe'));

writeFileSync(join(project, 'everytest.config.ts'), `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 1, timeout: 20_000 });
`);

function check(name, spec) {
  writeFileSync(join(project, `${name}.spec.ts`), `import { mkdirSync, writeFileSync } from 'node:fs';
import { test, expect } from 'everytest';
const said = async (desktop) => (await desktop.getByText(/ in /).textContent()) ?? '';
${spec}`);
  const { stdout, stderr, status, error } = spawnSync(everytest, ['check', '--retries=0', '--no-session', `${name}.spec.ts`], { cwd: project, encoding: 'utf8', timeout: 90_000 });
  assert.equal(error, undefined);
  assert.equal(status, 0, stdout + stderr);
}

test('the next test does not wait for a browser that stays', () => check('stays', `
test.use({ desktopOptions: { app: 'App.exe', args: ['stays'] } });
let ended = 0;
test('has an app', async ({ desktop }) => {
  await said(desktop);
  ended = Date.now();
});
test('has the next one soon', async ({ desktop }) => {
  await said(desktop);
  expect(Date.now() - ended).toBeLessThan(1500);
});
`));

test('the next test gets another folder if a browser still has the last', () => check('held', `
test.use({ desktopOptions: { app: 'App.exe', args: ['stays'] } });
let folder = '';
test('leaves a folder that is held', async ({ desktop }) => {
  folder = (await said(desktop)).split(' in ')[1];
  mkdirSync(folder + '/EBWebView');
  writeFileSync(folder + '/EBWebView/lockfile', '');
});
test('has another', async ({ desktop }) => {
  const next = (await said(desktop)).split(' in ')[1];
  expect(next).toMatch(/everytest-/);
  expect(next).not.toBe(folder);
});
`));

test('an app that starts again in a test finds what its browser wrote at its end', () => check('again', `
test.use({ desktopOptions: { app: 'App.exe', args: ['ends'] } });
test('starts again', async ({ desktop }) => {
  await expect(desktop.getByText('New in ')).toBeVisible();
  await desktop.launch();
  await expect(desktop.getByText('Saved in ')).toBeVisible();
});
`));
