// Every page fits a phone and a desktop, light and dark, and can be read. The pictures are kept for people to look at.
import { looksGood, SCHEMES, SIZES } from './looks';
import { expect, test } from './shop';

const of = (test: string) => `test=${encodeURIComponent(test)}`;
const PAGES = {
  'sign-in': '/sign-in', runs: '/acme', failed: '/runs/r_214', live: '/runs/r_215', passed: '/runs/r_213', nothing: '/runs/r_212', refused: '/runs/r_216', stopped: '/runs/r_149',
  terminal: `/runs/r_214?${of('cli.spec.ts#11')}`, 'phone-test': `/runs/r_214?${of('phone.spec.ts#12')}`, 'no-steps': `/runs/r_214?${of('price.spec.ts#13')}`, skipped: `/runs/r_214?${of('language.spec.ts#10')}`,
  times: '/runs/r_214?times', machines: '/acme/machines', gone: '/nobody',
};
/** Something that is there once a page is whole. */
const WHOLE = { runs: '.runs li', failed: '.shot img', live: '.shot img', passed: '.lengths li', nothing: '.middle', refused: '.middle', stopped: '.tests', terminal: '.terminal', 'phone-test': '.shot img', 'no-steps': '.middle', skipped: '.middle', times: '.lane', machines: '.facts' };

for (const [width, height] of SIZES) {
  for (const colorScheme of SCHEMES) {
    test.describe(`${width} pixels, ${colorScheme}`, () => {
      test.beforeEach(async ({ page }) => {
        await page.setViewportSize({ width, height });
        await page.emulateMedia({ colorScheme });
      });

      test('every page fits', async ({ pages, page }) => {
        for (const [name, path] of Object.entries(PAGES)) {
          await pages.open(path);
          await expect(page.locator(WHOLE[name] ?? 'h1').first(), name).toBeVisible();
          await expect.poll(() => page.evaluate(() => [...document.images].every(image => image.complete)), name).toBe(true);
          await looksGood(page, name);
        }
      });

      test('words of any length stay in their place', async ({ pages, page }) => {
        const long = 'Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichenschachtel';
        const names = /Place order|Pay now|Delivery free|places an order|pays with a saved card|adds a mug|shop-web|checkout-words|checkout\.spec\.ts|Say what|words\.txt|Mara|Tinmug|there is no such/g;
        await page.route(/\/v1\/(me|runs|accounts)/, async route => {
          // That of a run that goes on does not end.
          if (route.request().url().includes('r_215/events') || /pictures/.test(route.request().url())) return route.continue();
          const answer = await route.fetch();
          await route.fulfill({ response: answer, body: (await answer.text()).replace(names, long) });
        });
        for (const name of ['runs', 'failed', 'passed', 'refused', 'machines', 'gone'] as const) {
          await pages.open(PAGES[name]);
          await expect(page.locator(WHOLE[name] ?? 'h1').first(), name).toBeVisible();
          if (name === 'failed') await expect(page.locator('.why p').first()).toContainText(long);
          await looksGood(page, `long-${name}`);
          if (name === 'failed') {
            await page.getByRole('button', { name: 'Network' }).click();
            await looksGood(page, 'long-network');
          }
          if (name !== 'runs') continue;
          await page.locator('.switch summary').click();
          await looksGood(page, 'long-menu');
        }
      });

      test('what opens on a page fits', async ({ pages, page }) => {
        await pages.open('/acme');
        await page.locator('.switch summary').click();
        await expect(page.locator('.switch [aria-current]')).toBeVisible();
        await looksGood(page, 'menu');
        await pages.open('/runs/r_214');
        await page.getByRole('button', { name: 'Carry on from step 5' }).click();
        await expect(page.getByRole('dialog')).toBeVisible();
        await looksGood(page, 'carry-on');
      });
    });
  }
}
