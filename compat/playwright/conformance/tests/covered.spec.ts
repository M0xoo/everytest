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

test('the menu of the right mouse button takes no click', async ({ page }) => {
  await page.setContent('<style>body { margin: 0; height: 600px }</style>');
  await page.evaluate(() => {
    for (const name of ['contextmenu', 'click']) addEventListener(name, () => (document.title += `${name},`));
  });
  await page.mouse.click(100, 100, { button: 'right' });
  await page.waitForTimeout(300);
  await page.mouse.click(130, 130);
  await expect(page).toHaveTitle('contextmenu,click,');
});
