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

    test(`words of any length stay in their place at ${width} pixels, ${colorScheme}`, async ({ pages, page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme });
      const long = 'Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichenschachtel';
      const names = /Place order|Pay now|Delivery free|places an order|pays with a saved card|adds a mug|shop-web|checkout-words|checkout\.spec\.ts|Mara|Acme|there is no such/g;
      await page.route(/\/v1\/(me|runs|accounts)/, async route => {
        // That of a run that goes on does not end.
        if (route.request().url().includes('r_215/events') || /pictures/.test(route.request().url())) return route.continue();
        const answer = await route.fetch();
        await route.fulfill({ response: answer, body: (await answer.text()).replace(names, long) });
      });
      for (const name of ['fixes', 'runs', 'failed', 'passed', 'refused', 'nothing'] as const) {
        await pages.open(PAGES[name]);
        await expect(page.getByRole('heading', { level: 1 }), name).toBeVisible();
        if (name === 'failed') await expect(page.locator('.why p').first()).toContainText(long);
        await looksGood(page, `long-${name}`);
        if (name !== 'fixes') continue;
        await page.locator('.switch summary').click();
        await looksGood(page, 'long-menu');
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
