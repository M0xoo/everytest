// Every page fits a phone and a desktop, light and dark, and can be read. The pictures are kept for people to look at.
import { looksGood, SCHEMES, SIZES } from './looks';
import { expect, test } from './shop';

const PAGES = { 'sign-in': '/sign-in', fixes: '/acme', runs: '/acme/runs', failed: '/runs/r_214', live: '/runs/r_215', passed: '/runs/r_213', refused: '/runs/r_216', nothing: '/nobody' };

for (const [width, height] of SIZES) {
  for (const colorScheme of SCHEMES) {
    test(`every page fits ${width} pixels, ${colorScheme}`, async ({ pages, page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme });
      for (const [name, path] of Object.entries(PAGES)) {
        await pages.open(path);
        await expect(page.getByRole('heading', { level: 1 }), name).toBeVisible();
        if (path.startsWith('/runs') && name !== 'refused') await expect(page.locator('.lane').first()).toBeVisible();
        if (name === 'live') await expect.poll(() => page.locator('.lane .on').evaluate((bar: Element) => bar.getBoundingClientRect().width)).toBeGreaterThan(40);
        await looksGood(page, name);
      }
    });

    test(`what opens on a page fits ${width} pixels, ${colorScheme}`, async ({ pages, page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme });
      await pages.open('/acme');
      await expect(page.locator('.item')).toHaveCount(3);
      await page.locator('.switch summary').click();
      await expect(page.locator('.switch [aria-current]')).toBeVisible();
      await looksGood(page, 'menu');
      await page.locator('.switch summary').click();
      await page.route('**/runs?limit=1', route => route.fulfill({ json: { runs: [{ id: 'r_217', state: 'running' }], more: true } }));
      await expect(page.getByText('There is something new.')).toBeVisible({ timeout: 15_000 });
      await looksGood(page, 'new');
    });
  }
}
