// Shows what `everytest profile` has printed, and takes the four pictures of it.
import { test } from 'everytest';
import { readFileSync } from 'node:fs';

const lines = readFileSync(process.env.PROFILE!, 'utf8').split('\n');
const escaped = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;');
// On a phone: how the run went, and where its time went, without the words in the last column.
const table = lines.slice(lines.findIndex((line) => line.startsWith('  Where the ')));
const short = [lines[0], '', ...table.slice(0, table.indexOf('')).map((line) => line.slice(0, 37))];
const sizes = [
  { name: 'profiler-run', viewport: { width: 1280, height: 800 }, rows: lines.slice(0, lines.indexOf('  Slowest actions')), font: '15px/21px', padding: '30px 36px' },
  { name: 'profiler-run-phone', viewport: { width: 390, height: 520 }, rows: short, font: '14px/27px', padding: '24px 18px' },
];

for (const colorScheme of ['light', 'dark'] as const) {
  for (const { name, viewport, rows, font, padding } of sizes) {
    test.describe(`${name}-${colorScheme}`, () => {
      test.use({ colorScheme, viewport, deviceScaleFactor: 2 });
      test('is taken', async ({ page }) => {
        await page.setContent(`<!doctype html><link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Geist+Mono&display=block"><style>
          body{margin:0;background:light-dark(#f6f7f8,#121418);color:light-dark(#17191d,#eff1f4);color-scheme:light dark}
          pre{margin:0;padding:${padding};font:${font} "Geist Mono";font-variant-ligatures:none;overflow:hidden}</style>
          <pre>$ everytest profile\n${escaped(rows.join('\n'))}</pre>`);
        await page.evaluate(() => document.fonts.load('15px "Geist Mono"'));
        await page.screenshot({ path: `${process.env.OUT}/${name}-${colorScheme}.png` });
      });
    });
  }
}
