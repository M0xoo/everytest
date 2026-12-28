// Every page fits a phone and a desktop, light and dark, and can be read. The pictures are kept for people to look at.
import { join } from 'node:path';
import { expect, test } from './shop';

const PAGES = { 'sign-in': '/sign-in', fixes: '/acme', runs: '/acme/runs', first: '/mara', failed: '/runs/r_214', live: '/runs/r_215', passed: '/runs/r_213', refused: '/runs/r_216', nothing: '/nobody' };

/** Text whose colour is too close to what is behind it, as WCAG measures it. */
function faint() {
  const canvas = document.createElement('canvas').getContext('2d', { willReadFrequently: true })!;
  const channels = (color: string) => {
    canvas.clearRect(0, 0, 1, 1);
    canvas.fillStyle = color;
    canvas.fillRect(0, 0, 1, 1);
    return [...canvas.getImageData(0, 0, 1, 1).data];
  };
  const light = (color: number[]) => {
    const [r, g, b] = color.map(part => part / 255).map(part => (part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const found: string[] = [];
  for (const element of document.querySelectorAll('body *')) {
    const text = [...element.childNodes].filter(node => node.nodeType === 3).map(node => node.textContent!.trim()).join('');
    if (!text || !(element as HTMLElement).checkVisibility({ opacityProperty: true }) || element.closest('.skip, noscript')) continue;
    let behind: Element | null = element;
    while (behind && channels(getComputedStyle(behind).backgroundColor)[3] < 255) behind = behind.parentElement;
    const [a, b] = [light(channels(getComputedStyle(element).color)), light(channels(getComputedStyle(behind ?? document.documentElement).backgroundColor))];
    const contrast = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    if (contrast < 4.5) found.push(`${text.slice(0, 40)}: ${contrast.toFixed(2)}`);
  }
  return found;
}

for (const [width, height] of [[1440, 900], [390, 844]]) {
  for (const colorScheme of ['light', 'dark'] as const) {
    test(`every page fits ${width} pixels, ${colorScheme}`, async ({ pages, page }) => {
      await page.setViewportSize({ width, height });
      await page.emulateMedia({ colorScheme });
      for (const [name, path] of Object.entries(PAGES)) {
        await pages.open(path);
        await expect(page.getByRole('heading', { level: 1 }), name).toBeVisible();
        if (path.startsWith('/runs') && name !== 'refused') await expect(page.locator('.lane').first()).toBeVisible();
        await page.evaluate(() => document.fonts.ready);
        await page.screenshot({ path: join(__dirname, `.everytest/pictures/${name}-${width}-${colorScheme}.png`), fullPage: true });
        expect(await page.evaluate(() => document.documentElement.scrollWidth), `${name} is not wider than the screen`).toBeLessThanOrEqual(width);
        expect(await page.evaluate(faint), `${name} can be read`).toEqual([]);
      }
    });
  }
}
