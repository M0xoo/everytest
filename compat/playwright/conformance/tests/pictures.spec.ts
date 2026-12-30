import { existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';
import { expect, test } from '@playwright/test';

const PAGE = `<style>
    body { margin: 0; height: 1500px; background: linear-gradient(#fff, #cde) }
    #box { position: absolute; left: 20.4px; top: 30.6px; width: 100px; height: 50px; background: teal; border-radius: 8px }
    #low { position: absolute; left: 40px; top: 1200px; width: 80px; height: 40px; background: tomato }
    #spin { position: absolute; left: 200px; top: 30px; width: 40px; height: 40px; background: navy; animation: spin 1s infinite }
    @keyframes spin { to { transform: rotate(1turn) } }
  </style><div id="box">Tea</div><div id="low">Low</div><div id="spin"></div><input style="position: absolute; top: 100px" autofocus>`;

test.beforeEach(({ page }) => page.setContent(PAGE));

const size = (png: Buffer) => [png.readUInt32BE(16), png.readUInt32BE(20)];

test('pictures have the size of what they show', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 300 });
  expect(size(await page.screenshot())).toEqual([400, 300]);
  expect(size(await page.screenshot({ fullPage: true }))).toEqual([400, 1500]);
  expect(size(await page.screenshot({ clip: { x: 10, y: 10, width: 50, height: 20 } }))).toEqual([50, 20]);
  expect(size(await page.locator('#box').screenshot())).toEqual([101, 51]);
  expect(size(await page.locator('#low').screenshot())).toEqual([80, 40]);
  expect(await page.evaluate(() => scrollY)).toBeGreaterThan(0);
  const photo = await page.screenshot({ type: 'jpeg', quality: 50 });
  expect([photo[0], photo[1]]).toEqual([0xff, 0xd8]);
});

test('leaves the background out only when told to', async ({ page }) => {
  await page.setContent('<h1>Tea</h1>');
  const white = await page.screenshot();
  for (const fullPage of [false, true]) expect((await page.screenshot({ omitBackground: true, fullPage })).equals(white)).toBe(false);
  expect((await page.screenshot()).equals(white)).toBe(true);
});

test('the box of an element in a frame is where it is in the window', async ({ page }) => {
  await page.setContent('<body style="margin: 0"><iframe srcdoc="<body style=margin:0><b style=position:absolute;left:5px;top:7px;width:9px;height:11px></b>" style="border: 0; position: absolute; left: 50px; top: 60px"></iframe>');
  const inside = page.frameLocator('iframe').locator('b');
  expect(await inside.boundingBox()).toEqual({ x: 55, y: 67, width: 9, height: 11 });
  expect(size(await inside.screenshot())).toEqual([9, 11]);
});

test('compares with stored pictures', async ({ page }) => {
  test.slow();
  // It takes pictures until two are the same, for which a busy machine needs more than the 500 ms of the config.
  const patient = expect.configure({ timeout: 3_000 });
  await patient(page).toHaveScreenshot('page.png');
  await patient(page).toHaveScreenshot('whole.png', { fullPage: true });
  await patient(page.locator('#box')).toHaveScreenshot('box.png');
  await patient(page.locator('#low')).toHaveScreenshot(['parts', 'low.png']);
  await patient(page).toHaveScreenshot('masked.png', { mask: [page.locator('div')], maskColor: '#00ff00' });
  await patient(page).toHaveScreenshot('clear.png', { omitBackground: true, clip: { x: 0, y: 0, width: 300, height: 100 } });
  await patient(page).toHaveScreenshot();
  await page.locator('#box').evaluate((box) => {
    scrollTo(0, 0);
    box.style.background = 'gold';
  });
  await patient(page).not.toHaveScreenshot('page.png');
  await patient(page).toHaveScreenshot('page.png', { maxDiffPixels: 6000 });
});

test('says how pictures differ', async ({ page }) => {
  await page.locator('#box').evaluate((box) => (box.style.background = 'gold'));
  await expect(page).toHaveScreenshot('page.png', { timeout: 1500 });
});

test('waits for a page that changes', async ({ page }) => {
  await page.locator('#box').evaluate((box) => {
    let turn = 0;
    const timer = setInterval(() => {
      box.style.width = `${(turn += 10)}px`;
      if (turn === 200) box.style.width = '100px';
      if (turn === 200) clearInterval(timer);
    }, 10);
  });
  await expect(page).toHaveScreenshot('page.png', { timeout: 2000 });
});

test('compares texts and data', async ({ page }) => {
  expect('one\ntwo\nthree').toMatchSnapshot('lines.txt');
  expect('one\ntwo\nfour').not.toMatchSnapshot('lines.txt');
  expect(Buffer.from([1, 2, 3])).toMatchSnapshot('some.bin');
  expect(await page.locator('#box').screenshot({ scale: 'css' })).toMatchSnapshot('box-itself.png');
});

test('says how texts differ', () => {
  expect('one\n2\nthree').toMatchSnapshot('lines.txt');
});

test('stores what is missing, and fails once', () => {
  const file = test.info().snapshotPath('fresh.txt');
  if (test.info().retry === 0) rmSync(file, { force: true });
  expect(existsSync(file)).toBe(false);
  expect('fresh').toMatchSnapshot('fresh.txt');
});
