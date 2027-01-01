import { test, expect } from '@playwright/test';

test.describe('network', () => {
  const out = (page: any) => page.locator('#out');
  test.beforeEach(async ({ page }) => { await page.goto('/network'); });

  test('waits for a response', async ({ page }) => {
    const waiting = page.waitForResponse('**/api/echo?*');
    await page.locator('#go').click();
    const response = await waiting;
    expect([response.status(), response.ok(), response.url(), response.headers()['content-type']]).toEqual([200, true, 'http://127.0.0.1:4197/api/echo?from=page', 'application/json']);
    expect(await response.json()).toMatchObject({ method: 'POST', query: '?from=page', body: '{"a":1}' });
    const request = response.request();
    expect([request.method(), request.resourceType(), request.postData(), request.postDataJSON(), request.isNavigationRequest()]).toEqual(['POST', 'fetch', '{"a":1}', { a: 1 }, false]);
    expect((await request.allHeaders())['content-type']).toBe('application/json');
    expect(await response.finished()).toBeNull();
    expect(await request.response()).toBe(response);
  });
  test('waits by a function or an expression', async ({ page }) => {
    const [request, response] = await Promise.all([
      page.waitForRequest((r) => r.method() === 'POST'), page.waitForResponse(async (r) => (await r.text()).includes('page')), page.locator('#go').click(),
    ]);
    expect(response.request()).toBe(request);
    const again = page.waitForRequest(/echo/);
    await page.locator('#go').click();
    expect((await again).url()).toContain('from=page');
    await expect(page.waitForResponse('/never', { timeout: 100 })).rejects.toThrow();
  });
  test('tells of requests in order', async ({ page }) => {
    const seen: string[] = [];
    const path = (url: string) => new URL(url).pathname;
    page.on('request', (r) => seen.push(`> ${r.method()} ${path(r.url())} ${r.redirectedFrom() ? 'again' : ''}`));
    page.on('response', (r) => seen.push(`< ${r.status()} ${path(r.url())}`));
    page.on('requestfinished', (r) => seen.push(`= ${path(r.url())}`));
    const failed = page.waitForEvent('requestfailed');
    await page.locator('#moved').click();
    await expect(out(page)).toHaveText('moved');
    await page.waitForTimeout(50);
    expect(seen).toEqual(['> GET /api/moved ', '< 302 /api/moved', '= /api/moved', '> GET /api/echo again', '< 200 /api/echo', '= /api/echo']);
    await page.route('**/api/echo*', (route) => route.abort('connectionrefused'));
    await page.locator('#go').click();
    expect((await failed).failure()).toEqual({ errorText: 'net::ERR_CONNECTION_REFUSED' });
  });
  test('answers in place of the server', async ({ page }) => {
    await page.route('/api/echo?from=*', async (route) => {
      expect(route.request().postDataJSON()).toEqual({ a: 1 });
      await route.fulfill({ status: 201, json: { mine: true }, headers: { 'X-Mine': 'yes' } });
    }, { times: 1 });
    const waiting = page.waitForResponse(/echo/);
    await page.locator('#go').click();
    await expect(out(page)).toHaveText('{"mine":true}');
    const response = await waiting;
    expect([response.status(), response.headers()['x-mine'], await response.json()]).toEqual([201, 'yes', { mine: true }]);
    await page.locator('#go').click();
    await expect(out(page)).toContainText('from=page');
  });
  test('changes requests and answers', async ({ page }) => {
    await page.route('**/*', (route) => route.fallback({ headers: { ...route.request().headers(), 'x-extra': 'added' } }));
    await page.route(/echo/, async (route) => {
      const response = await route.fetch();
      const body = await response.json();
      await route.fulfill({ response, json: { ...body, body: 'changed' } });
    });
    await page.locator('#go').click();
    await expect(out(page)).toContainText('"body":"changed"');
    await page.unroute(/echo/);
    await page.route((url) => url.pathname === '/api/echo', (route) => route.fallback({ postData: 'other' }));
    await page.locator('#go').click();
    await expect(out(page)).toContainText('"extra":"added","body":"other"');
    await page.unrouteAll();
    await page.locator('#go').click();
    await expect(out(page)).toContainText('"extra":null');
  });
  for (const kind of ['page', 'context'] as const) {
    test(`${kind}.unrouteAll() forgives a handler that still thinks`, async ({ page, context }) => {
      const routed = { page, context }[kind];
      const asked = Promise.withResolvers<void>();
      const forgotten = Promise.withResolvers<void>();
      await routed.route('**/api/echo?*', async (route) => {
        asked.resolve();
        await forgotten.promise;
        await route.fulfill({ body: 'late' });
      });
      await page.locator('#go').click();
      await asked.promise;
      await routed.unrouteAll({ behavior: 'ignoreErrors' });
      forgotten.resolve();
      await expect(out(page)).toContainText('"extra":null');
    });
    test(`${kind}.unrouteAll() waits for a handler that still thinks`, async ({ page, context }) => {
      const routed = { page, context }[kind];
      const asked = Promise.withResolvers<void>();
      await routed.route('**/api/echo?*', async (route) => {
        asked.resolve();
        await new Promise((done) => setTimeout(done, 100));
        await route.fulfill({ body: 'slow' });
      });
      await page.locator('#go').click();
      await asked.promise;
      await routed.unrouteAll({ behavior: 'wait' });
      await expect(out(page)).toHaveText('slow');
      await page.locator('#go').click();
      await expect(out(page)).toContainText('"extra":null');
    });
  }
  test('answers for another origin', async ({ page, context }) => {
    await page.locator('#other').click();
    await expect(out(page)).toHaveText('refused');
    await context.route('http://localhost:4197/**', (route) => route.fulfill({ body: 'from afar', contentType: 'text/plain' }));
    await page.locator('#other').click();
    await expect(out(page)).toHaveText('from afar');
  });
  test('routes the page itself', async ({ page, context }) => {
    await context.route('**/made-up', (route) => route.fulfill({ contentType: 'text/html', body: '<h1>Made up</h1>' }));
    await page.goto('/made-up');
    await expect(page.getByRole('heading')).toHaveText('Made up');
    const second = await context.newPage();
    await second.goto('/made-up');
    await expect(second.getByRole('heading')).toHaveText('Made up');
  });
  test('answers dialogs', async ({ page }) => {
    await page.locator('#ask').click();
    await expect(out(page)).toHaveText('falsenull');
    const asked: string[] = [];
    page.on('dialog', async (dialog) => {
      asked.push(`${dialog.type()} ${dialog.message()} ${dialog.defaultValue()}`);
      await dialog.accept(dialog.type() === 'prompt' ? 'Bob' : undefined);
    });
    await page.locator('#ask').click();
    await expect(out(page)).toHaveText('trueBob');
    expect(asked).toEqual(['confirm Sure? ', 'prompt Name? Ada']);
  });
  test('hears the console and errors', async ({ page }) => {
    const [message, error] = await Promise.all([page.waitForEvent('console'), page.waitForEvent('pageerror'), page.locator('#log').click()]);
    expect([message.type(), message.text()]).toEqual(['warning', 'careful 3 true']);
    expect([error.name, error.message]).toEqual(['TypeError', 'broken page']);
  });
  test('fails for an error in a route', async ({ page }) => {
    test.fail();
    await page.route('**/echo*', () => { throw new Error('handler broke'); });
    await page.locator('#go').click();
    await page.waitForTimeout(100);
  });
  test('is idle after the last answer, whatever a stream of events does', async ({ page }) => {
    await page.addInitScript(() => {
      new EventSource('/api/events');
      fetch('/api/late').then((answer) => answer.text()).then((text) => { document.title = text; });
    });
    await page.goto('/network');
    await page.waitForLoadState('networkidle');
    expect(await page.title()).toBe('late');
  });
});
