import { expect, test, type Page } from '@playwright/test';

/** A page whose top left corner is covered, and what was clicked at last in it. */
async function open(page: Page, body: string) {
  await page.setContent(`<style>
    body { margin: 0 }
    header { position: fixed; inset: 0 auto auto 0; width: 60px; height: 30px; background: tan }
    main { padding: 100px }
    [role=gridcell], .none { display: contents }
    button { display: block; width: 80px; height: 40px }
    #far { height: 3000px }
  </style><header>Top</header><main>${body}</main>`);
  await page.evaluate(() => {
    addEventListener('click', (event) => (document.title = `${(event.target as Element).id} ${event.offsetX},${event.offsetY}`));
  });
}

test('clicks an element that has no box where what it holds is', async ({ page }) => {
  await open(page, '<div role="gridcell"><button id="one">1</button><button id="two">2</button></div>');
  await page.getByRole('gridcell').click();
  await expect(page).toHaveTitle('one 38,18');
});

test('clicks through elements without a box, one in the other', async ({ page }) => {
  await open(page, '<div role="gridcell"><!-- none --><i hidden>x</i><span class="none"><button id="deep">1</button></span></div>');
  await page.getByRole('gridcell').click();
  await expect(page).toHaveTitle('deep 38,18');
});

test('clicks the text of an element without a box', async ({ page }) => {
  await open(page, '<div role="gridcell" id="cell">only text</div>');
  await page.getByRole('gridcell').click();
  await expect(page).toHaveTitle(/^cell /);
});

test('scrolls to an element without a box', async ({ page }) => {
  await open(page, '<div id="far"></div><div role="gridcell"><button id="low">1</button></div>');
  await page.getByRole('gridcell').click();
  await expect(page).toHaveTitle('low 38,18');
  expect(await page.evaluate(() => scrollY)).toBeGreaterThan(1000);
});

test('points at an element without a box', async ({ page }) => {
  await open(page, '<div role="gridcell"><button id="one" onmouseover="this.textContent = `over`">1</button></div>');
  await page.getByRole('gridcell').hover();
  await expect(page.locator('#one')).toHaveText('over');
});

test('scrolls to an element without a box when asked to', async ({ page }) => {
  for (const inside of ['<button>1</button>', 'only text']) {
    await open(page, `<div id="far"></div><div role="gridcell">${inside}</div>`);
    await page.getByRole('gridcell').scrollIntoViewIfNeeded();
    expect(await page.evaluate(() => scrollY)).toBeGreaterThan(1000);
  }
});

test('an element without a box shows when something in it does', async ({ page }) => {
  await open(page, '<div class="none">text</div><div class="none"><b>1</b></div><div class="none"><!-- note --></div><div class="none"> <i hidden>2</i></div>');
  for (const [at, isSeen] of [true, true, false, false].entries()) expect(await page.locator('.none').nth(at).isVisible()).toBe(isSeen);
});
