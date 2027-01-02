import { createServer } from 'node:http';
import { expect, test as base } from '../project';

/** An address whose pages the browser may keep, and how often each was asked for. */
const test = base.extend<{ place: { url: string; asked: string[] } }>({
  place: async ({}, use) => {
    const asked: string[] = [];
    const server = createServer((request, response) => {
      asked.push(request.url!);
      if (request.url!.startsWith('/endless')) {
        response.writeHead(200, { 'content-type': 'application/octet-stream', 'content-disposition': 'attachment; filename="endless.bin"' });
        return void response.write('the beginning');
      }
      const type = request.url === '/kept.js' ? 'text/javascript' : 'text/html';
      response.writeHead(200, { 'content-type': type, 'cache-control': 'max-age=3600' });
      response.end(type === 'text/html' ? '<title>place</title><script src="/kept.js"></script><p>here</p>' : 'window.kept = true;');
    });
    await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
    await use({ url: `http://localhost:${(server.address() as { port: number }).port}/`, asked });
    server.closeAllConnections();
    server.close();
  },
});

const CONFIG = `import { defineConfig, devices } from 'everytest';
export default defineConfig({ workers: 1, projects: [{ name: 'firefox', use: devices['Desktop Firefox'] }] });`;

test('a test finds nothing of the one before it', async ({ project, place }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { expect, test } from 'everytest';
const left = () => ({ cookie: document.cookie, local: localStorage.length, session: sessionStorage.length });
const isAllowed = () => navigator.permissions.query({ name: 'geolocation' }).then(({ state }) => state);
// More than there are browsers that wait, so some get one that was used.
for (const name of ['first', 'second', 'third', 'fourth']) {
  test(name, async ({ page, context }) => {
    await page.goto('${place.url}');
    expect(await page.evaluate(left)).toEqual({ cookie: '', local: 0, session: 0 });
    expect(await page.evaluate(() => indexedDB.databases())).toEqual([]);
    expect(await page.evaluate(isAllowed)).toBe('prompt');
    expect(context.pages()).toHaveLength(1);
    await page.evaluate(() => {
      document.cookie = 'who=me; max-age=1000';
      localStorage.who = sessionStorage.who = 'me';
      return new Promise((done) => (indexedDB.open('mine').onsuccess = done)).then(() => {});
    });
    await context.grantPermissions(['geolocation']);
    expect(await page.evaluate(isAllowed)).toBe('granted');
    await page.evaluate(() => void window.open('/other'));
    await expect.poll(() => context.pages().length).toBe(2);
  });
}`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
  expect(said).toContain('4 passed');
  // What one test loaded was not kept for the next.
  expect(place.asked.filter((path) => path === '/kept.js')).toHaveLength(4);
});

test('what one test typed is not offered to the next', async ({ project, place }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { expect, test } from 'everytest';
for (const name of ['first', 'second', 'third', 'fourth']) {
  test(name, async ({ page }) => {
    await page.goto('${place.url}');
    await page.setContent('<form onsubmit="done.textContent = who.value; return false"><input id="who" name="who"><br><button>Send</button></form><p id="done"></p>');
    await page.locator('#who').click();
    await page.locator('#who').pressSequentially('Ada');
    await page.waitForTimeout(500);
    await page.getByRole('button').click();
    await expect(page.locator('#done')).toHaveText('Ada', { timeout: 1000 });
  });
}`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
});

test('contexts of one test share nothing', async ({ project, place }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('two contexts', async ({ page, browser }) => {
  await page.goto('${place.url}');
  await page.evaluate(() => { document.cookie = 'who=me'; localStorage.who = 'me'; });
  const context = await browser.newContext();
  const other = await context.newPage();
  await other.goto('${place.url}');
  expect(await other.evaluate(() => document.cookie + localStorage.length)).toBe('0');
  await context.close();
  expect(await page.evaluate(() => document.cookie + localStorage.length)).toBe('who=me1');
});`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
});

test('the mouse reaches all of a page that is larger than the window', async ({ project }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { expect, test } from 'everytest';
test.use({ viewport: { width: 2400, height: 1700 } });
test('far away', async ({ page }) => {
  await page.setContent('<button style="position: fixed; right: 0; bottom: 0" onclick="this.textContent = \\'clicked\\'">far</button>');
  await page.getByRole('button').click();
  await expect(page.getByRole('button')).toHaveText('clicked');
  await page.setViewportSize({ width: 2700, height: 1900 });
  await page.mouse.click(2695, 1895);
});`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
});

test('stops a download', async ({ project, place }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('download', async ({ page }) => {
  await page.goto('${place.url}');
  const [download] = await Promise.all([page.waitForEvent('download'), page.evaluate(() => { location.href = '/endless'; })]);
  expect(download.suggestedFilename()).toBe('endless.bin');
  await download.cancel();
  expect(await download.failure()).toBe('canceled');
  await expect(download.path()).rejects.toThrow('canceled');
  await expect(page.getByText('here')).toBeVisible();
  for (const round of [1, 2]) {
    const [other] = await Promise.all([page.waitForEvent('download'), page.evaluate((round) => { location.href = '/endless?' + round; }, round)]);
    expect(other.suggestedFilename()).toBe('endless.bin');
  }
});`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
});

test('does what WebDriver BiDi has no command for', async ({ project, place }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('print', async ({ page }) => {
  await page.emulateMedia({ media: 'print' });
  expect(await page.evaluate(() => matchMedia('print').matches)).toBe(true);
  await page.emulateMedia({ media: null, colorScheme: 'dark', reducedMotion: 'reduce', forcedColors: 'active', contrast: 'more' });
  const seen = ['print', '(prefers-color-scheme: dark)', '(prefers-reduced-motion: reduce)', '(forced-colors: active)', '(prefers-contrast: more)'];
  expect(await page.evaluate((all) => all.map((one) => matchMedia(one).matches), seen)).toEqual([false, true, true, true, true]);
});
test.describe('touch', () => {
  test.use({ hasTouch: true });
  test('touch', async ({ page }) => {
    await page.goto('${place.url}');
    expect(await page.evaluate(() => 'ontouchstart' in window)).toBe(true);
  });
});
test.describe('no scripts', () => {
  test.use({ javaScriptEnabled: false });
  test('no scripts', async ({ page }) => {
    await page.setContent('<p>as sent</p><noscript>off</noscript><script>document.querySelector("p").textContent = "changed"</script>');
    await expect(page.locator('p')).toHaveText('as sent');
    await expect(page.locator('noscript')).toBeVisible();
  });
});`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
  expect(said).toContain('3 passed');
});

test('pages cannot reach the privileges of the browser', async ({ project, place }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { expect, test } from 'everytest';
test('no privileges', async ({ page }) => {
  await page.goto('${place.url}');
  const seen = await page.evaluate(() => [typeof (globalThis as any).ChromeUtils?.importESModule, typeof (globalThis as any).Services]);
  expect(seen).toEqual(['undefined', 'undefined']);
  await expect(page.goto('chrome://browser/content/browser.xhtml')).rejects.toThrow('is a page of the browser itself');
});`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(0);
});

test('typed passwords are not kept', async ({ project }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { test } from 'everytest';
test('sign in', async ({ page }) => {
  await page.setContent('<input id="name"><input id="password" type="password">');
  await page.locator('#name').fill('Ada');
  await page.locator('#password').fill('hunter-22');
  await page.locator('#password').pressSequentially('sesame-33');
  await page.keyboard.type('swordfish-44');
  throw new Error('stop here');
});`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode, said).toBe(1);
  expect(said).toContain('stop here');
  const kept = said + project.read('.everytest/last-run.json');
  expect(kept).toContain("fill('Ada')");
  for (const secret of ['hunter-22', 'sesame-33', 'swordfish-44']) expect(kept).not.toContain(secret);
});

test('says what Firefox cannot do', async ({ project }) => {
  project.write({
    'everytest.config.ts': CONFIG,
    'a.spec.ts': `import { test } from 'everytest';
test.use({ bypassCSP: true });
test('policy', async ({ page }) => { await page.setContent('<p>here</p>'); });`,
  });
  const { said, exitCode } = await project.check();
  expect(exitCode).toBe(1);
  expect(said).toContain('bypassCSP');
});
