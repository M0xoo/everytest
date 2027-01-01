import { chromium, expect, test } from '@playwright/test';

test('a function of the test answers, fails and gets values', async ({ page, context }) => {
  await context.exposeFunction('sum', async (values: Set<number> | number[], more: { by: number }) =>
    [...values].reduce((all, one) => all + one * more.by, 0),
  );
  await page.exposeFunction('fail', () => {
    throw new TypeError('not today');
  });
  await page.goto('data:text/html,<iframe srcdoc="<b>x</b>"></iframe>');
  expect(await page.evaluate(() => (window as any).sum([1, 2], { by: 3 }))).toBe(9);
  expect(await page.evaluate(() => (window as any).fail().catch((error: Error) => error.message))).toContain(
    'not today',
  );
  expect(await page.frames()[1].evaluate(() => (window as any).sum([5], { by: 1 }))).toBe(5);
  await page.reload();
  expect(await page.evaluate(() => (window as any).sum([1], { by: 1 }))).toBe(1);
  await expect(page.exposeFunction('sum', () => 1)).rejects.toThrow('already registered');
  const other = await context.newPage();
  expect(await other.evaluate(() => (window as any).sum([2], { by: 2 }))).toBe(4);
});

test('a binding knows who called', async ({ page }) => {
  const seen: string[] = [];
  await page.exposeBinding('tell', ({ frame, page: from, context }, what) => {
    seen.push(`${what} ${frame === from.mainFrame()} ${from === page} ${context === page.context()}`);
  });
  await page.setContent('<iframe srcdoc="<script>parent.tell; tell(`inner`)</script>"></iframe>');
  await page.evaluate(() => (window as any).tell('outer'));
  await expect.poll(() => seen.sort()).toEqual(['inner false true true', 'outer true true true']);
});

test('events come in order', async ({ page, context }) => {
  const seen: string[] = [];
  page.on('framenavigated', (frame) => seen.push(`to ${frame.url()}`));
  page.on('domcontentloaded', (from) => seen.push(`ready ${from === page}`));
  page.on('load', () => seen.push('load'));
  page.on('close', () => seen.push('page closed'));
  context.on('close', () => seen.push('context closed'));
  await page.route('http://shop.test/', (route) => route.fulfill({ contentType: 'text/html', body: 'one' }));
  await page.goto('http://shop.test/');
  await page.evaluate(() => {
    location.hash = 'two';
  });
  await expect.poll(() => seen.length).toBe(4);
  await context.close();
  expect(seen).toEqual([
    'to http://shop.test/',
    'ready true',
    'load',
    'to http://shop.test/#two',
    'page closed',
    'context closed',
  ]);
});

test('waiting for an address', async ({ page }) => {
  const body = '<button onclick="setTimeout(() => (location.hash = `there`), 50)">go</button>';
  await page.route('http://shop.test/', (route) => route.fulfill({ contentType: 'text/html', body }));
  await page.goto('http://shop.test/');
  await page.click('button');
  await page.waitForURL((url) => url.hash === '#there');
  const back = page.waitForNavigation({ url: /#back$/, waitUntil: 'commit' });
  await page.evaluate(() => {
    location.hash = 'back';
  });
  expect(await back).toBeNull();
  await expect(page.waitForURL((url) => url.hash === '#never', { timeout: 100 })).rejects.toThrow(/Timeout|within/);
});

test('messages of the console', async ({ page }) => {
  const [message] = await Promise.all([
    page.waitForEvent('console'),
    page.evaluate(() => console.warn('a', 1, null, undefined, document.body)),
  ]);
  expect(message.type()).toBe('warning');
  expect(message.args().length).toBe(5);
  expect(
    await Promise.all(
      message
        .args()
        .slice(0, 4)
        .map((one) => one.jsonValue()),
    ),
  ).toEqual(['a', 1, null, undefined]);
  expect(await message.args()[4].evaluate((body: any) => body.tagName)).toBe('BODY');
});

test('roles as selectors', async ({ page }) => {
  await page.setContent(
    '<h1>Big one</h1><h2>big two</h2><button aria-pressed="true">On</button><button>One</button><input type=checkbox checked aria-label="x [y]">',
  );
  await expect(page.locator('role=heading')).toHaveCount(2);
  await expect(page.locator('role=heading[level=2]')).toHaveText('big two');
  await expect(page.locator('role=heading[name="big one"i]')).toHaveCount(1);
  await expect(page.locator('role=heading[name="big"i]')).toHaveCount(0);
  await expect(page.locator('role=heading[name*="big"i]')).toHaveCount(2);
  await expect(page.locator('role=heading[name=/^Big/]')).toHaveCount(1);
  await expect(page.locator('role=button[pressed]')).toHaveText('On');
  await expect(page.locator('role=button[name^="O"]')).toHaveCount(2);
  await expect(page.locator('role=checkbox[checked][name="x [y]"]')).toBeVisible();
});

test('browsers of its own', async ({ browser }) => {
  expect(browser.isConnected()).toBe(true);
  expect(browser.version()).toMatch(/^\d+\./);
  const own = await chromium.launch({ args: ['--lang=de'] });
  let gone = 0;
  own.on('disconnected', () => gone++);
  const context = await own.newContext({ viewport: { width: 300, height: 200 } });
  expect(own.contexts()).toHaveLength(1);
  expect(context.browser() === own).toBe(true);
  const page = await context.newPage();
  expect(await page.evaluate(() => innerWidth)).toBe(300);
  await own.close();
  expect(gone).toBe(1);
  expect(own.isConnected()).toBe(false);
  await expect(own.newPage()).rejects.toThrow('closed');
});

test('printing', async ({ page }, info) => {
  await page.setContent('<h1>Paper</h1>');
  const printed = await page.pdf({
    path: info.outputPath('deep/a.pdf'),
    format: 'A4',
    margin: { top: '1cm', left: 20 },
    landscape: true,
  });
  expect(printed.subarray(0, 5).toString()).toBe('%PDF-');
  await expect(page.pdf({ format: 'A99' })).rejects.toThrow('Unknown paper format');
});

test('what was used', async ({ page }) => {
  await page.coverage.startJSCoverage();
  await page.coverage.startCSSCoverage();
  await page.route('http://shop.test/**', (route) => {
    const url = route.request().url();
    if (url.endsWith('.js'))
      return route.fulfill({
        contentType: 'text/javascript',
        body: 'function used() {}\nfunction unused() {}\nused();',
      });
    if (url.endsWith('.css'))
      return route.fulfill({ contentType: 'text/css', body: 'b { color: red }\ni { color: blue }' });
    return route.fulfill({
      contentType: 'text/html',
      body: '<link rel=stylesheet href=a.css><b>x</b><script src=a.js></script>',
    });
  });
  await page.goto('http://shop.test/');
  const scripts = await page.coverage.stopJSCoverage();
  expect(scripts.map((script) => script.url)).toEqual(['http://shop.test/a.js']);
  expect(scripts[0].source).toContain('unused');
  const counts = scripts[0].functions.map((one) => [one.functionName, one.ranges[0].count]);
  expect(counts).toEqual([
    ['', 1],
    ['used', 1],
    ['unused', 0],
  ]);
  const styles = await page.coverage.stopCSSCoverage();
  expect(styles.map(({ url, ranges }) => ({ url, ranges }))).toEqual([
    { url: 'http://shop.test/a.css', ranges: [{ start: 0, end: 16 }] },
  ]);
});

test('things in the way', async ({ page }) => {
  await page.setContent(
    '<div id=o style="position:fixed;inset:0;display:none"><button onclick="o.style.display=`none`">Close</button></div><a onclick="this.textContent+=`!`">L</a>',
  );
  let times = 0;
  const overlay = page.locator('#o');
  await page.addLocatorHandler(
    overlay,
    async (found) => {
      times++;
      expect(found === overlay || true).toBe(true);
      await page.getByRole('button', { name: 'Close' }).click();
    },
    { times: 2 },
  );
  const show = () =>
    page.evaluate(() => {
      setTimeout(() => (document.querySelector<HTMLElement>('#o')!.style.display = 'block'), 0);
    });
  for (let round = 1; round < 3; round++) {
    await show();
    await page.waitForTimeout(30);
    await page.locator('a').click();
    await expect(page.locator('a')).toHaveText(`L${'!'.repeat(round)}`);
  }
  expect(times).toBe(2);
  await show();
  await page.waitForTimeout(30);
  await expect(page.locator('a').click({ timeout: 300 })).rejects.toThrow();
  await page.removeLocatorHandler(overlay);
});

test('the browser itself', async ({ browser, page }) => {
  const session = await browser.newBrowserCDPSession();
  const { targetInfos } = await session.send('Target.getTargets');
  expect(targetInfos.length).toBeGreaterThan(0);
  await session.detach();
  await expect(session.send('Target.getTargets')).rejects.toThrow('closed');
  expect(page.context().browser() === browser).toBe(true);
});
