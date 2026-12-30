import { join } from 'node:path';
import { test as base, expect } from '@playwright/test';

const pause = (time: number) => new Promise((done) => setTimeout(done, time));
const executablePath = join(__dirname, 'support/slow-browser');

const test = base.extend<{ slow: string; patient: string; hasty: string }, { shared: string }>({
  shared: [async ({}, use) => { await pause(2_500); await use('shared'); }, { scope: 'worker' }],
  slow: async ({}, use) => { await pause(2_500); await use('slow'); },
  patient: [async ({}, use) => { await pause(2_500); await use('patient'); }, { timeout: 5_000 }],
  hasty: [async ({}, use) => { await pause(1_000); await use('hasty'); }, { timeout: 300 }],
});
test.use({ launchOptions: { executablePath } });
test.describe.configure({ timeout: 2_000 });

test('does not count the start of the browser', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('body')).toBeVisible();
});
test('counts a browser that the test starts itself', async () => {
  const { chromium } = await import('@playwright/test');
  await (await chromium.launch({ executablePath, args: ['--no-first-run'] })).close();
});
test('does not count a worker fixture', ({ shared }) => expect(shared).toBe('shared'));
test('counts a fixture of the test', ({ slow }) => expect(slow).toBe('slow'));
test('does not count a fixture with a limit of its own', ({ patient }) => expect(patient).toBe('patient'));
test('ends a fixture at its own limit', ({ hasty }) => expect(hasty).toBe('hasty'));
test('has all of its time after such a fixture', async ({ patient }) => {
  await pause(1_200);
  expect(patient).toBe('patient');
});
test('still ends at its limit after such a fixture', async ({ patient }) => {
  await pause(2_500);
});
