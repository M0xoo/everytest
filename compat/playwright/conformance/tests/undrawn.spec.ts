// What nobody can see is hardly ever drawn, or not at all, and a click there is no less of a click.
import { expect, test, type FrameLocator, type Page } from '@playwright/test';

test.setTimeout(20_000);

const send = async (place: Page | FrameLocator, name: string) => {
  await place.getByLabel('Name').fill(name, { timeout: 5_000 });
  await place.getByRole('button', { name: 'Send' }).click({ timeout: 5_000 });
  await expect(place.locator('#done')).toHaveText(`Hello ${name}?`);
};

/** A page with a frame of another site, 3000 pixels down. */
const withFrame = async (page: Page, style = '') => {
  await page.goto('/form');
  await page.setContent(`<p style="height: 3000px">Far away</p><iframe src="http://localhost:4197/form" style="${style}"></iframe>`);
  return page.frameLocator('iframe');
};

test('in a page behind another', async ({ page, context }) => {
  await page.goto('/form');
  const other = await context.newPage();
  await other.goto('/form');
  await other.bringToFront();
  await send(page, 'Ada');
  await send(other, 'Grace');
  await send(page, 'Edith');
});

test('in a page that opened another in front of itself', async ({ page }) => {
  await page.goto('/form');
  const opened = page.waitForEvent('popup');
  await page.evaluate(() => void open('/form'));
  await (await opened).waitForLoadState();
  await send(page, 'Ada');
});

test('in a frame that is out of sight', async ({ page }) => {
  await send(await withFrame(page), 'Ada');
});

test('in a frame that was seen and is out of sight again', async ({ page }) => {
  const frame = await withFrame(page);
  await send(frame, 'Ada');
  await page.evaluate(() => scrollTo(0, 0));
  await send(frame, 'Grace');
});

test('in a frame that cannot be seen through', async ({ page }) => {
  await send(await withFrame(page, 'opacity: 0'), 'Ada');
});

test('not in a frame that takes no room', async ({ page }) => {
  const frame = await withFrame(page, 'display: none');
  await expect(frame.getByRole('button', { name: 'Send' }).click({ timeout: 1_000 })).rejects.toThrow('Timeout');
});

test.describe('in a browser with windows', () => {
  // Nobody wants those on their own screen.
  test.skip(process.platform !== 'linux' || !process.env.DISPLAY, 'needs a screen');
  test.use({ headless: false, channel: 'chrome' });

  test('in a tab in the background', async ({ page, context }) => {
    await page.goto('/form');
    const other = await context.newPage();
    await other.goto('/form');
    await other.bringToFront();
    await send(page, 'Ada');
  });

  test('in a window that is made small', async ({ page, context }) => {
    await page.goto('/form');
    const cdp = await context.newCDPSession(page);
    const { windowId } = await cdp.send('Browser.getWindowForTarget');
    await cdp.send('Browser.setWindowBounds', { windowId, bounds: { windowState: 'minimized' } });
    await send(page, 'Ada');
  });
});
