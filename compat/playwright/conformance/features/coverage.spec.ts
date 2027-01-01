import { expect, test } from '@playwright/test';
test('coverage', async ({ page }) => {
  await page.coverage.startJSCoverage();
  await page.goto('data:text/html,<script>1</script>');
  expect(Array.isArray(await page.coverage.stopJSCoverage())).toBe(true);
});
