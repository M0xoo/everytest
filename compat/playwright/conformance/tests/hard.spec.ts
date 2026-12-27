import { test, expect } from '@playwright/test';

test.describe.configure({ mode: 'parallel' });

test('fails: runs out of time', async () => { test.setTimeout(300); await new Promise(() => {}); });
test('fails: kills its process', () => { process.exit(3); });
test('fails: throws later', async () => { setTimeout(() => { throw new Error('late'); }, 10); await new Promise((r) => setTimeout(r, 100)); });
test('fails: never closes a promise', async ({ page }) => { test.setTimeout(400); await page.waitForSelector('#nowhere'); });
test('survives its neighbours', async ({ page }) => { await page.goto('/'); await expect(page.getByRole('heading')).toBeVisible(); });

test.describe('broken hook', () => {
  test.beforeAll(() => { throw new Error('no'); });
  test('fails: because of beforeAll', () => {});
});
