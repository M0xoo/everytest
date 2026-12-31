// Two apps are open at once, and the process that uses one of them ends: `node --test selftest/windows/apps.mjs`, after
// examples/desktop/windows/build.ps1. The other app goes on.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';

const root = join(import.meta.dirname, '../..');
const everytest = process.env.EVERYTEST_UNDER_TEST ?? join(root, 'target/release/everytest.exe');
const project = mkdtempSync(join(tmpdir(), 'apps-'));
for (const name of ['Loses', 'Keeps']) copyFileSync(join(root, 'examples/desktop/windows/build/Notes.exe'), join(project, `${name}.exe`));

writeFileSync(join(project, 'everytest.config.ts'), `import { defineConfig } from 'everytest';
export default defineConfig({ workers: 2, fullyParallel: true, timeout: 60_000 });
`);
writeFileSync(join(project, 'both.ts'), `import { existsSync, writeFileSync } from 'node:fs';
import { expect } from 'everytest';
export const say = (what: string) => writeFileSync(what, '');
export const hear = (what: string) => expect.poll(() => existsSync(what), { timeout: 30_000 }).toBe(true);
`);
writeFileSync(join(project, 'loses.spec.ts'), `import { execFileSync } from 'node:child_process';
import { test, expect } from 'everytest';
import { hear, say } from './both';
test.use({ desktopOptions: { app: 'Loses.exe' } });
test('loses the process that uses its app', async ({ desktop }) => {
  await expect(desktop.getByTestId('summary')).toContainText('0 notes');
  await hear('is-open');
  const ask = "(Get-CimInstance Win32_Process -Filter \\"Name='Loses.exe'\\").ParentProcessId";
  process.kill(Number(execFileSync('powershell', ['-NoProfile', '-NonInteractive', '-Command', ask], { encoding: 'utf8' })));
  say('has-ended');
  await desktop.getByRole('button', { name: 'Add' }).click();
});
`);
writeFileSync(join(project, 'keeps.spec.ts'), `import { test, expect } from 'everytest';
import { hear, say } from './both';
test.use({ desktopOptions: { app: 'Keeps.exe' } });
test('keeps its app', async ({ desktop }) => {
  await expect(desktop.getByTestId('summary')).toContainText('0 notes');
  say('is-open');
  await hear('has-ended');
  await desktop.getByTestId('title').fill('Buy milk');
  await desktop.getByRole('button', { name: 'Add' }).click();
  await expect(desktop.getByTestId('summary')).toContainText('1 notes');
});
test('gets an app after that', async ({ desktop }) => {
  await expect(desktop.getByTestId('summary')).toContainText('0 notes');
});
`);

test('an app goes on when the process that uses another one ends', () => {
  const env = { ...process.env, NO_COLOR: '1' };
  const { stdout, stderr, status, error } = spawnSync(everytest, ['check', '--retries=0'], { cwd: project, env, encoding: 'utf8', timeout: 180_000 });
  const said = stdout + stderr;
  assert.equal(error, undefined, said);
  assert.match(said, /✓.*keeps its app/, said);
  assert.match(said, /✓.*gets an app after that/, said);
  assert.match(said, /✗.*loses the process that uses its app/, said);
  assert.match(said, /the process that uses the app ended/, said);
  assert.equal(status, 1, said);
});
