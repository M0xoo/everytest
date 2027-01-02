import { execFileSync } from 'node:child_process';
import { test, expect } from 'everytest';

const APP = '../../../examples/desktop/app/build/Workbench.app';
const FRONT = "ObjC.import('AppKit'); $.NSWorkspace.sharedWorkspace.frontmostApplication.localizedName.js";

// A hidden app is never in front, and one that is shown not while it starts.
test.use({ desktopOptions: { app: APP, shown: true } });
const STARTS_WITHIN = 2_500;

test('types into the field of a page', async ({ desktop }) => {
  const field = desktop.getByRole('document').getByRole('textbox', { name: 'Customer' });
  await expect(field).toBeVisible({ timeout: 10_000 });
  await field.fill('Ada', { timeout: 5_000 });
  await new Promise((done) => setTimeout(done, STARTS_WITHIN));
  execFileSync('open', ['-a', `${__dirname}/${APP}`]);
  await expect.poll(() => execFileSync('osascript', ['-l', 'JavaScript', '-e', FRONT], { encoding: 'utf8' }).trim()).toBe('Workbench');
  await field.type(' B', { timeout: 5_000 });
  await field.press('Backspace', { timeout: 5_000 });
  await expect(field).toHaveValue('Ada ');
  await field.fill('Bob', { timeout: 5_000 });
  await expect(field).toHaveValue('Bob');
});
