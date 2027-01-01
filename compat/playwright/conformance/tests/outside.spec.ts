import { expect, test } from '@playwright/test';

test('a forced click on what is outside of the window fails', async ({ page }) => {
  await page.setContent(`<button id="away" style="position: fixed; top: -500px" onclick="this.dataset.pressed = 1">Away</button>
    <button id="below" style="margin-top: 3000px" onclick="this.dataset.pressed = 1">Below</button>`);
  const error = await page.locator('#away').click({ force: true, timeout: 3000 }).catch((error) => error);
  expect(error).toBeInstanceOf(Error);
  await expect(page.locator('#away')).not.toHaveAttribute('data-pressed');
  await page.locator('#below').click({ force: true });
  await expect(page.locator('#below')).toHaveAttribute('data-pressed', '1');
});
