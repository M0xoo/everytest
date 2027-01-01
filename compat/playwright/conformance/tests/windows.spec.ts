import { readFileSync } from 'node:fs';
import { test, expect } from '@playwright/test';

// Pages are served by routes of the context, which windows must have before they load anything.
test.beforeEach(async ({ context, page }) => {
  await context.route('**/window/**', (route) => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith('.txt')) {
      return route.fulfill({ body: 'the report', headers: { 'content-disposition': 'attachment; filename="report 1.txt"' } });
    }
    return route.fulfill({
      contentType: 'text/html',
      body: `<title>${path}</title><h1>${path}</h1>
        <a href="/window/second" target="_blank">Second</a>
        <a href="/window/third" target="_blank" rel="opener">Third</a>
        <a href="/window/file.txt">Get</a><a href="/window/file.txt" target="_blank">Get beside</a>
        <button onclick="window.open('/window/opened', 'named', 'width=300,height=200')">Open</button>
        <button onclick="window.open().document.write('<p>written</p>')">Blank</button>
        <button onclick="window.close()">Close</button>
        <button onclick="const link = document.createElement('a'); link.download = 'made.json';
          link.href = window.URL.createObjectURL(new Blob(['{}'])); link.click()">Make</button>`,
    });
  });
  await page.goto('/window/first');
});

test('a link opens a window without an opener', async ({ page, context }) => {
  const [opened] = await Promise.all([context.waitForEvent('page'), page.getByText('Second').click()]);
  await expect(opened).toHaveTitle('/window/second');
  expect(opened.url()).toContain('/window/second');
  expect(context.pages()).toEqual([page, opened]);
  expect(await opened.evaluate(() => window.opener === null)).toBe(true);
  expect(opened.viewportSize()).toEqual(page.viewportSize());
});

test('a window and its opener know each other', async ({ page }) => {
  const coming = page.waitForEvent('popup');
  await page.getByText('Third').click();
  const popup = await coming;
  expect(await popup.opener()).toBe(page);
  expect(await page.opener()).toBeNull();
  await popup.evaluate(() => (window.opener.document.title = 'changed'));
  await expect(page).toHaveTitle('changed');
});

test('scripts and settings are there before the page of a window', async ({ page, context }) => {
  await context.addInitScript(() => ((window as any).early = document.querySelector('h1') === null));
  await context.setExtraHTTPHeaders({ 'x-mark': 'yes' });
  const seen: string[] = [];
  context.on('request', async (request) => seen.push(`${new URL(request.url()).pathname} ${(await request.allHeaders())['x-mark']}`));
  const [popup] = await Promise.all([page.waitForEvent('popup'), page.getByRole('button', { name: 'Open' }).click()]);
  await popup.waitForLoadState();
  expect(await popup.evaluate(() => (window as any).early)).toBe(true);
  expect(seen).toContain('/window/opened yes');
});

test('an empty window can be written to', async ({ page }) => {
  const [popup] = await Promise.all([page.waitForEvent('popup'), page.getByRole('button', { name: 'Blank' }).click()]);
  expect(popup.url()).toBe('about:blank');
  await expect(popup.locator('p')).toHaveText('written');
});

test('windows that close themselves say so', async ({ page, context }) => {
  const [popup] = await Promise.all([page.waitForEvent('popup'), page.getByRole('button', { name: 'Open' }).click()]);
  // The window can be gone before the click that closes it is done, which then fails.
  const click = popup.getByRole('button', { name: 'Close' }).click();
  await Promise.all([popup.waitForEvent('close'), click.catch((error) => expect(error.message).toContain('closed'))]);
  expect(popup.isClosed()).toBe(true);
  expect(context.pages()).toEqual([page]);
  await expect(popup.locator('h1').click()).rejects.toThrow('closed');
});

test('pages of our own are told, too', async ({ context }) => {
  const [told, made] = await Promise.all([context.waitForEvent('page'), context.newPage()]);
  expect(told).toBe(made);
  await made.bringToFront();
});

test('downloads a file', async ({ page }, testInfo) => {
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByText('Get', { exact: true }).click()]);
  expect(download.suggestedFilename()).toBe('report 1.txt');
  expect(download.url()).toContain('/window/file.txt');
  expect(download.page()).toBe(page);
  expect(await download.failure()).toBeNull();
  expect(readFileSync(await download.path(), 'utf8')).toBe('the report');
  const copy = testInfo.outputPath('deep', 'copy.txt');
  await download.saveAs(copy);
  expect(readFileSync(copy, 'utf8')).toBe('the report');
  await expect(page).toHaveTitle('/window/first');
});

test('downloads what the page made', async ({ page }) => {
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('button', { name: 'Make' }).click()]);
  expect(download.suggestedFilename()).toBe('made.json');
  expect(readFileSync(await download.path(), 'utf8')).toBe('{}');
});

test('a download that nobody accepts', async ({ browser }) => {
  const context = await browser.newContext({ acceptDownloads: false });
  const page = await context.newPage();
  await page.setContent(`<a download="a.txt" href="data:text/plain,a">Get</a>`);
  const [download] = await Promise.all([page.waitForEvent('download'), page.getByText('Get').click()]);
  expect(await download.failure()).toContain('acceptDownloads');
  await expect(download.path()).rejects.toThrow('acceptDownloads');
  await context.close();
});
