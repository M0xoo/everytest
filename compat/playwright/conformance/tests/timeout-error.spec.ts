import { errors, expect, test } from '@playwright/test';

test('every call that waits in vain throws a TimeoutError', async ({ page }) => {
  await page.goto('/form');
  const timeout = 50;
  for (const wait of [
    () => page.locator('nothing').click({ timeout }),
    () => page.locator('nothing').waitFor({ timeout }),
    () => page.waitForEvent('dialog', { timeout }),
    () => page.waitForURL('**/nowhere', { timeout }),
    () => page.waitForFunction(() => false, undefined, { timeout }),
    () => page.waitForResponse('**/nothing', { timeout }),
  ]) {
    const error = await wait().catch((error) => error);
    expect(error, String(wait)).toBeInstanceOf(errors.TimeoutError);
    expect(error).toBeInstanceOf(Error);
    expect(error.name).toBe('TimeoutError');
  }
});

test('other errors are none', async ({ page }) => {
  const thrown = await page.evaluate(() => { throw new Error('no'); }).catch((error) => error);
  expect(thrown).toBeInstanceOf(Error);
  expect(thrown instanceof errors.TimeoutError).toBe(false);
  const unmet = await expect(page.locator('nothing')).toBeVisible({ timeout: 50 }).catch((error) => error);
  expect(unmet instanceof errors.TimeoutError).toBe(false);
});

test('a test can make one', () => {
  const error = new errors.TimeoutError('too late');
  expect([error.name, error.message, error instanceof Error]).toEqual(['TimeoutError', 'too late', true]);
});
