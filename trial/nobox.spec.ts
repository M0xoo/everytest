import { test } from '@playwright/test';
const pageOf = (body: string) => `<style>body{margin:0}.none{display:contents}button{display:block;width:80px;height:40px;border:5px solid;box-sizing:border-box}</style><main style="padding:100px">${body}</main>`;
const near = '<div class="none" id="t"><button id="one">1</button><button id="two">2</button></div>';
const far = `<div style="height:3000px"></div>${near}`;
const words = '<div style="height:3000px"></div><div id="around"><div class="none" id="t">only text</div></div>';
const comment = '<div class="none" id="t"><!-- note --></div>';
const probes: Record<string, [string, (page: any) => Promise<unknown>]> = {
  'position': [near, (page) => page.locator('#t').click({ position: { x: 3, y: 4 }, timeout: 2000 })],
  'force': [near, (page) => page.locator('#t').click({ force: true, timeout: 2000 })],
  'far': [far, (page) => page.locator('#t').click({ timeout: 2000 })],
  'far text': [words, (page) => page.locator('#t').click({ timeout: 2000 })],
  'box': [near, (page) => page.locator('#t').boundingBox()],
  'scroll': [far, (page) => page.locator('#t').scrollIntoViewIfNeeded({ timeout: 2000 })],
  'scroll text': [words, (page) => page.locator('#t').scrollIntoViewIfNeeded({ timeout: 2000 })],
  'picture': [near, async (page) => (await page.locator('#t').screenshot({ timeout: 2000 })).length],
  'comment is visible': [comment, (page) => page.locator('#t').isVisible()],
  'in viewport': [near, async (page) => page.evaluate(() => document.querySelector('#t')!.getClientRects().length)],
};
for (const [name, [body, act]] of Object.entries(probes)) {
  test(name, async ({ page }) => {
    await page.setContent(pageOf(body));
    await page.evaluate(() => addEventListener('click', (e: any) => (document.title = `${e.target.id} ${e.offsetX},${e.offsetY}`)));
    const said = await act(page).then((value) => JSON.stringify(value), (error) => String(error.message).split('\n').slice(0, 9).join(' | '));
    console.log(`PROBE ${name}: ${said}; title ${await page.title()}; scrolled ${await page.evaluate(() => scrollY)}`);
  });
}
