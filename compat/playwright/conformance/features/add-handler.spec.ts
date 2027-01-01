import { expect, test } from '@playwright/test';
test('add-handler', async ({ page }) => {
  await page.setContent(
    '<div id=o style="position:fixed;inset:0"><button onclick="o.remove()">Close</button></div><a onclick="document.title=1">L</a>',
  );
  await page.addLocatorHandler(page.locator('#o'), async () => {
    await page.getByText('Close').click();
  });
  await page.getByText('L', { exact: true }).click();
  expect(await page.title()).toBe('1');
});
