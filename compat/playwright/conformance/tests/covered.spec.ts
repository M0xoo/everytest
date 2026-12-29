import { expect, test } from '@playwright/test';

const cover = (place: string) => `<style>
    body { margin: 0 }
    #cover { position: fixed; left: 0; right: 0; ${place}; background: tan }
    .space { height: 2000px }
    button { display: block; height: 40px }
  </style><div class="space"></div><button onclick="document.title = 'clicked'">Go</button><div class="space"></div><div id="cover"></div>`;

for (const [name, place, scrolled] of [
  ['the lower part', 'top: 40%; bottom: 0', 2000],
  ['the upper part', 'top: 0; bottom: 40%', 1320],
  ['the middle', 'top: 20%; bottom: 20%', 1320],
] as const) {
  test(`clicks what something covers in ${name} of the window`, async ({ page }) => {
    await page.setContent(cover(place));
    await page.locator('button').click();
    await expect(page).toHaveTitle('clicked');
    expect(await page.evaluate(() => scrollY)).toBe(scrolled);
  });
}

test('waits for a cover to go away', async ({ page }) => {
  await page.setContent(cover('top: 0; bottom: 0'));
  await page.evaluate(() => setTimeout(() => document.querySelector('#cover')!.remove(), 300));
  await page.locator('button').click();
  await expect(page).toHaveTitle('clicked');
});
