// Runs once while the picture is made, so that what a browser reads is loaded early on every machine from then on.
import { test, expect } from 'everytest';

test('a browser works here', async ({ page }) => {
  await page.setContent('<button onclick="this.textContent = \'Saved\'">Save</button>');
  await page.getByRole('button', { name: 'Save' }).click();
  await expect(page.getByRole('button')).toHaveText('Saved');
});
