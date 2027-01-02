import { createServer } from 'node:http';
import { expect, test as base } from 'everytest';
const PAGES: Record<string, string> = {
  '/': `<!doctype html><title>one</title><h1>One</h1><a href="/two">two</a><input id=i><button onclick="document.title = 'pressed'">b</button>
<iframe name=f src="/in"></iframe><input type=file id=p><div style="height:3000px"></div><p id=end>end</p>`,
  '/two': '<!doctype html><title>two</title><h1>Two</h1><script>console.log("hello", 2); fetch("/data").then((r) => r.text()).then((t) => (document.body.dataset.got = t));</script>',
  '/in': '<!doctype html><button onclick="this.textContent = 2">1</button>',
};
const test = base.extend<{ at: string }>({
  at: async ({}, use) => {
    const server = createServer((request, response) => {
      if (request.url === '/file') return void response.writeHead(200, { 'content-disposition': 'attachment; filename="a.txt"' }).end('the file');
      response.writeHead(200, { 'content-type': 'text/html' }).end(PAGES[request.url!] ?? 'from the server');
    });
    await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
    await use(`http://localhost:${(server.address() as { port: number }).port}`);
    server.closeAllConnections();
    server.close();
  },
});
test('loads', async ({ page, at }) => { await page.goto(at); await expect(page).toHaveTitle('one'); await expect(page.locator('h1')).toHaveText('One'); });
test('evaluates', async ({ page }) => {
  expect(await page.evaluate(() => 6 * 7)).toBe(42);
  await expect(page.evaluate(() => { throw new Error('mine'); })).rejects.toThrow('mine');
});
test('clicks', async ({ page, at }) => { await page.goto(at); await page.locator('button').click(); await expect(page).toHaveTitle('pressed'); });
test('follows a link', async ({ page, at }) => { await page.goto(at); await page.getByText('two').click(); await expect(page.locator('h1')).toHaveText('Two'); expect(page.url()).toBe(`${at}/two`); await page.goBack(); await expect(page).toHaveTitle('one'); });
test('types', async ({ page, at }) => { await page.goto(at); await page.locator('#i').fill('é日本'); await expect(page.locator('#i')).toHaveValue('é日本'); await page.locator('#i').press('End'); await page.keyboard.type('ab C'); await page.keyboard.press('Backspace'); await expect(page.locator('#i')).toHaveValue('é日本ab '); });
test('works in a frame', async ({ page, at }) => { await page.goto(at); const inner = page.frameLocator('iframe').locator('button'); await inner.click(); await expect(inner).toHaveText('2'); });
test('routes', async ({ page, at }) => { await page.route('**/data', (route) => route.fulfill({ body: 'from the test' })); await page.goto(`${at}/two`); await expect(page.locator('body')).toHaveAttribute('data-got', 'from the test'); });
test('hears', async ({ page, at }) => { const said: string[] = []; page.on('console', (m) => said.push(m.text())); const answer = page.waitForResponse('**/data'); await page.goto(`${at}/two`); expect(await (await answer).text()).toBe('from the server'); await expect.poll(() => said).toEqual(['hello 2']); });
test('takes a picture', async ({ page, at }) => { await page.goto(at); expect((await page.screenshot()).readUInt32BE(16)).toBe(1280); });
test('chooses files', async ({ page, at }) => { await page.goto(at); await page.locator('#p').setInputFiles({ name: 'x.txt', mimeType: 'text/plain', buffer: Buffer.from('x') }); expect(await page.locator('#p').evaluate((e: HTMLInputElement) => e.files![0].name)).toBe('x.txt'); });
test('asks for files', async ({ page, at }) => { await page.goto(at); const [chooser] = await Promise.all([page.waitForEvent('filechooser'), page.locator('#p').click()]); await chooser.setFiles({ name: 'y.txt', mimeType: 'text/plain', buffer: Buffer.from('y') }); expect(await page.locator('#p').evaluate((e: HTMLInputElement) => e.files![0].name)).toBe('y.txt'); });
test('answers a dialog', async ({ page }) => { page.on('dialog', (d) => d.accept('me')); expect(await page.evaluate(() => prompt('who'))).toBe('me'); });
test('opens a window', async ({ page, at }) => { await page.goto(at); const [other] = await Promise.all([page.waitForEvent('popup'), page.evaluate(() => void window.open('/two'))]); await expect(other).toHaveTitle('two'); });
test('downloads', async ({ page, at }) => { await page.goto(at); const [got] = await Promise.all([page.waitForEvent('download'), page.evaluate(() => void (location.href = '/file'))]); expect(got.suggestedFilename()).toBe('a.txt'); expect(await got.failure()).toBeNull(); });
test('keeps cookies', async ({ context, page, at }) => { await context.addCookies([{ name: 'a', value: 'b', url: at }]); await page.goto(at); expect(await page.evaluate(() => document.cookie)).toBe('a=b'); expect((await context.cookies())[0].name).toBe('a'); });
test('finds no cookies', async ({ page, at }) => { await page.goto(at); expect(await page.evaluate(() => document.cookie)).toBe(''); });
test('moves within', async ({ page, at }) => { await page.goto(at); await page.evaluate(() => history.pushState(null, '', '/else')); expect(page.url()).toBe(`${at}/else`); });
test('scrolls', async ({ page, at }) => { await page.goto(at); await page.mouse.move(100, 400); await page.mouse.wheel(0, 200); await expect.poll(() => page.evaluate(() => scrollY)).toBe(200); });
test('tells', async ({ page, at }) => {
  await page.exposeFunction('told', (a: number) => a + 1);
  await page.goto(at);
  expect(await page.evaluate(() => (globalThis as any).told(1))).toBe(2);
});
test('moves in a frame', async ({ page, at }) => {
  await page.goto(at);
  const frame = page.frame('f')!;
  await frame.evaluate(() => history.pushState(null, '', '/else'));
  expect(frame.url()).toBe(`${at}/else`);
  await frame.evaluate(() => void (location.hash = 'there'));
  await expect.poll(() => frame.url()).toBe(`${at}/else#there`);
  await page.evaluate(() => history.replaceState(null, '', '/third'));
  expect(page.url()).toBe(`${at}/third`);
});
test('fills once', async ({ page, at }) => {
  await page.goto(at);
  await page.evaluate(() => ['keydown', 'input'].forEach((name) => addEventListener(name, (event: any) => ((window as any).heard ??= []).push([name, event.data ?? null, event.inputType ?? null]))));
  await page.locator('#i').fill('Ada');
  expect(await page.evaluate(() => (window as any).heard)).toEqual([['input', 'Ada', 'insertText']]);
  await expect(page.locator('#i')).toHaveValue('Ada');
});
test('holds an element', async ({ page, at }) => {
  await page.goto(at);
  const held = (await page.$('h1'))!;
  expect(await held.textContent()).toBe('One');
  expect(await (await page.$('iframe'))!.contentFrame()).toBe(page.frame('f'));
});
test('comes from another page', async ({ page, at }) => {
  await page.goto(at, { referer: 'http://from.test/' });
  expect(await page.evaluate(() => document.referrer)).toBe('http://from.test/');
});
test('goes on in a frame', async ({ page, at }) => { await page.goto(at); await page.frame('f')!.goto(`${at}/two`); await expect(page.frameLocator('iframe').locator('h1')).toHaveText('Two'); });
test('opens a tab', async ({ page, context, at }) => {
  await page.goto(at);
  const [other] = await Promise.all([context.waitForEvent('page'), page.getByText('two').click({ modifiers: ['Control'] })]);
  await expect(other).toHaveTitle('two');
  expect(page.url()).toBe(`${at}/`);
});
test.describe('without scripts', () => {
  test.use({ javaScriptEnabled: false });
  test('clicks nothing', async ({ page, at }) => { await page.goto(at); await page.locator('button').click(); await expect(page).toHaveTitle('one'); });
});
test('takes another size', async ({ page, at }) => {
  await page.goto(at);
  for (const [width, height] of [[300, 200], [1500, 900], [400, 1000]]) {
    await page.setViewportSize({ width, height });
    expect(await page.evaluate(() => [innerWidth, innerHeight])).toEqual([width, height]);
  }
});
test('gets a large answer', async ({ page, at }) => {
  await page.route('**/large', (route) => route.fulfill({ body: 'x'.repeat(3_000_000) }));
  await page.goto(at);
  expect(await page.evaluate(async () => (await (await fetch('/large')).text()).length)).toBe(3_000_000);
});
test('drags', async ({ page }) => {
  await page.setContent(`<p id=a draggable=true ondragstart="event.dataTransfer.setData('text/plain', 'it')">a</p><p id=b ondragover="event.preventDefault()" ondrop="this.textContent = event.dataTransfer.getData('text/plain')">b</p>`);
  await page.locator('#a').dragTo(page.locator('#b'));
  await expect(page.locator('#b')).toHaveText('it');
});
test('leaves the background out', async ({ page }) => {
  await page.setContent('<p>a</p>');
  const white = await page.screenshot();
  expect(white.equals(await page.screenshot({ omitBackground: true }))).toBe(false);
  expect(white.equals(await page.screenshot())).toBe(true);
});
test.describe('with a finger', () => {
  test.use({ hasTouch: true });
  test('taps', async ({ page, at }) => {
    await page.goto(at);
    expect(await page.evaluate(() => ['ontouchstart' in window, navigator.maxTouchPoints])).toEqual([true, 1]);
    await page.evaluate(() => { window.ontouchstart = () => void (document.body.dataset.touched = 'yes'); addEventListener('click', () => { document.body.dataset.clicks = (document.body.dataset.clicks ?? '') + 1; }); });
    await page.locator('button').tap();
    await expect(page).toHaveTitle('pressed');
    await expect(page.locator('body')).toHaveAttribute('data-touched', 'yes');
    await expect(page.locator('body')).toHaveAttribute('data-clicks', '1');
  });
  test('taps what handles it', async ({ page }) => {
    await page.setContent('<button onclick="this.textContent += 1">b</button>');
    await page.evaluate(() => document.querySelector('button')!.addEventListener('touchend', (event) => { event.preventDefault(); (event.target as Element).textContent += 2; }));
    await page.locator('button').tap();
    await expect(page.locator('button')).toHaveText('b2');
  });
});
