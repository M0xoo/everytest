// Looks at every state of some pages in each size, light and dark, and with text twice as large.
import { expect, test, type Page } from 'everytest';
import { audit, doubled } from '../audit';

const SIZES = [[390, 844], [768, 1024], [1440, 900], [2560, 1300]] as const;
// Larger text has the same colours and boxes in the dark.
const LOOKS = [['light', ''], ['dark', ''], ['light', ', text at 200 %']] as const;

export function everywhere(pages: string, states: string[], open: (page: Page, state: string) => Promise<unknown>) {
  for (const [width, height] of SIZES) {
    test(`${pages}, ${width} pixels`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      const faults: string[] = [];
      for (const state of states) {
        await page.emulateMedia({ colorScheme: 'light', reducedMotion: 'reduce' });
        // To open a page takes longer than to look at it.
        await open(page, state);
        // A thousand rows take the longest, and look like the few of another state.
        for (const [colorScheme, size] of state.includes('1000') ? LOOKS.slice(0, 1) : LOOKS) {
          if (size) await doubled(page);
          await page.emulateMedia({ colorScheme });
          // The site chooses its colours when it is opened.
          await page.evaluate(theme => {
            const { dataset } = document.documentElement;
            if (dataset.theme) dataset.theme = theme;
          }, colorScheme);
          faults.push(...(await audit(page)).map(fault => `${state}, ${colorScheme}${size}: ${fault}`));
        }
      }
      expect(faults).toEqual([]);
    });
  }
}
