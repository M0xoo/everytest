import { open, STATES } from './cloud';
import { expect, test } from 'everytest';
import { everywhere } from './everywhere';

everywhere('the cloud pages', STATES, open);

test('a failure without a picture says why', async ({ page }) => {
  await open(page, 'replay, no screen');
  await expect(page.locator('.no-screen')).toHaveText('There is no picture of this failure. The screen was not drawn within 5 seconds after the test failed.');
});
