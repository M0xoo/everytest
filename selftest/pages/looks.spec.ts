// Every page fits a phone and a desktop, light and dark, and can be read. The pictures are kept for people to look at.
import { looksGood, SCHEMES, SIZES } from './looks';
import { expect, test } from './shop';

const PAGES = { 'sign-in': '/sign-in', fixes: '/acme', runs: '/acme/runs', first: '/mara', failed: '/runs/r_214', live: '/runs/r_215', passed: '/runs/r_213', refused: '/runs/r_216', nothing: '/nobody' };

for (const [width, height] of SIZES) {
  for (const colorScheme of SCHEMES) {
    test(`every page fits ${width} pixels, ${colorScheme}`, async ({ pages, page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme });
      for (const [name, path] of Object.entries(PAGES)) {
        await pages.open(path);
        await expect(page.getByRole('heading', { level: 1 }), name).toBeVisible();
        if (path.startsWith('/runs') && name !== 'refused') await expect(page.locator('.lane').first()).toBeVisible();
        await looksGood(page, name);
      }
    });
  }
}
