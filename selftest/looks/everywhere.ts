// Looks at every state of some pages in each size, light and dark, and with text twice as large.
import { expect, test, type Page } from 'everytest';
import { audit, doubled } from '../audit';

const SIZES = [[390, 844], [768, 1024], [1440, 900], [2560, 1300]] as const;

export function everywhere(pages: string, states: string[], open: (page: Page, state: string) => Promise<unknown>) {
  for (const [width, height] of SIZES) {
    for (const colorScheme of ['light', 'dark'] as const) {
      for (const isDoubled of [false, true]) {
        const looks = `${width} pixels, ${colorScheme}${isDoubled ? ', text at 200 %' : ''}`;
        test(`${pages}, ${looks}`, async ({ page }) => {
          await page.setViewportSize({ width, height });
          await page.emulateMedia({ colorScheme, reducedMotion: 'reduce' });
          const faults: string[] = [];
          for (const state of states) {
            await open(page, state);
            if (isDoubled) await doubled(page);
            const found = await audit(page);
            faults.push(...found.map(fault => `${state}: ${fault}`));
          }
          expect(faults).toEqual([]);
        });
      }
    }
  }
}
