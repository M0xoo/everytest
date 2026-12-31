// Shows what `everytest profile` has printed, and takes the four pictures of it.
import { expect, test } from 'everytest';
import { readFileSync } from 'node:fs';

const lines = readFileSync(process.env.PROFILE!, 'utf8').split('\n');
const escaped = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/--[\w-]+/g, '<nobr>$&</nobr>');
const part = (heading: string) => {
  const rest = lines.slice(lines.findIndex((line) => line.startsWith(heading)));
  return rest.slice(0, rest.indexOf(''));
};
const summary = lines.slice(0, lines.indexOf('')), faster = part('  What would'), largest = part('  Where the ').slice(0, 6);
// On a phone: only the first thing to change, and no words in the last column.
const narrow = [...faster.slice(0, 3).map((line) => line.replace(/^ {5,}/, '    ')), '', ...largest.map((line) => line.slice(0, 37))];
const sizes = [
  { name: 'profiler-run', viewport: { width: 1280, height: 800 }, rows: [...summary, '', ...faster, '', ...largest], font: '16px/43px', padding: '48px 36px' },
  { name: 'profiler-run-phone', viewport: { width: 390, height: 520 }, rows: [...summary, '', ...narrow], font: '13px/22px', padding: '24px 18px' },
];

for (const colorScheme of ['light', 'dark'] as const) {
  for (const { name, viewport, rows, font, padding } of sizes) {
    test.describe(`${name}-${colorScheme}`, () => {
      test.use({ colorScheme, viewport, deviceScaleFactor: 2 });
      test('is taken', async ({ page }) => {
        await page.setContent(`<!doctype html><link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Geist+Mono&display=block"><style>
          body{margin:0;background:light-dark(#f6f7f8,#121418);color:light-dark(#17191d,#eff1f4);color-scheme:light dark}
          main{padding:${padding};font:${font} "Geist Mono";font-variant-ligatures:none}
          p{margin:0;min-height:1lh;padding-left:4ch;text-indent:-4ch;white-space:pre-wrap}</style>
          <main>${['$ everytest profile', ...rows].map((row) => `<p>${escaped(row)}</p>`).join('')}</main>`);
        await page.evaluate(() => document.fonts.load('15px "Geist Mono"'));
        expect(await page.evaluate(() => document.querySelector('main')!.offsetHeight), 'the text fits').toBeLessThanOrEqual(viewport.height);
        await page.screenshot({ path: `${process.env.OUT}/${name}-${colorScheme}.png` });
      });
    });
  }
}
