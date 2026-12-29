import { expect, test } from '@playwright/test';

// Calls that many real suites make: ../../../real/api.mjs lists them.
const PAGE = `
  <style>.gone { display: none }</style>
  <label>Name <input id="name" value="Ada"></label><label>Fixed <input id="fixed" value="x" readonly></label>
  <input id="off" disabled><label><input type="checkbox" id="news" checked> News</label>
  <button id="save" class="big blue">Save</button><button id="never" disabled>Never</button>
  <p id="empty"></p><p id="hidden" class="gone">Secret</p><img alt="A red kite" src="data:,">
  <ul><li class="fruit first">Apple</li><li class="fruit">Pear <b>ripe</b></li><li>Nail</li></ul><pre id="log"></pre>
  <script>
    const field = document.querySelector('#name');
    for (const name of ['focus', 'blur', 'keydown', 'input']) field.addEventListener(name, (event) => { log.textContent += name + (event.key ?? '') + ' '; });
  </script>`;

test.describe('common calls', () => {
  test.beforeEach(({ page }) => page.setContent(PAGE));

  test('expect what an element is', async ({ page }) => {
    await expect(page.locator('#hidden')).toBeAttached();
    await expect(page.locator('#nobody')).not.toBeAttached();
    await expect(page.locator('#nobody')).toBeAttached({ attached: false });
    await expect(page.getByRole('button', { name: 'Save' })).toBeEnabled();
    await expect(page.locator('#never')).not.toBeEnabled();
    await expect(page.locator('#never')).toBeEnabled({ enabled: false });
    await expect(page.getByLabel('Name')).toBeEditable();
    await expect(page.getByLabel('Fixed')).not.toBeEditable();
    await expect(page.locator('#empty')).toBeEmpty();
    await expect(page.getByLabel('Name')).not.toBeEmpty();
    await expect(page.getByLabel('Name')).not.toBeFocused();
    await page.getByLabel('Name').focus();
    await expect(page.getByLabel('Name')).toBeFocused();
  });

  test('expect classes', async ({ page }) => {
    await expect(page.locator('#save')).toHaveClass('big blue');
    await expect(page.locator('#save')).toHaveClass(/blue/);
    await expect(page.locator('#save')).not.toHaveClass('big');
    await expect(page.locator('li')).toHaveClass(['fruit first', /fruit/, '']);
  });

  test('ask what an element is', async ({ page }) => {
    expect(await page.locator('#save').isEnabled()).toBe(true);
    expect(await page.locator('#never').isDisabled()).toBe(true);
    expect(await page.getByLabel('Fixed').isEditable()).toBe(false);
    expect(await page.locator('#hidden').isHidden()).toBe(true);
    expect(await page.locator('#nobody').isHidden()).toBe(true);
    expect(await page.getByLabel('News').isChecked()).toBe(true);
    expect(await page.locator('li').nth(1).innerHTML()).toBe('Pear <b>ripe</b>');
    expect(await page.locator('li').allInnerTexts()).toEqual(['Apple', 'Pear ripe', 'Nail']);
    await expect(page.getByAltText('red KITE')).toHaveCount(1);
    await expect(page.getByAltText('red kite', { exact: true })).toHaveCount(0);
  });

  test('checkboxes', async ({ page }) => {
    const news = page.getByLabel('News');
    await news.uncheck();
    await expect(news).not.toBeChecked();
    await news.uncheck();
    await news.setChecked(true);
    await expect(news).toBeChecked();
    await page.setChecked('#news', false);
    expect(await page.isChecked('#news')).toBe(false);
  });

  test('type key by key, insert and leave', async ({ page }) => {
    const name = page.getByLabel('Name');
    await name.clear();
    await page.locator('#log').evaluate((log) => { log.textContent = ''; });
    await name.pressSequentially('hi');
    await expect(page.locator('#log')).toHaveText('keydownh input keydowni input');
    await page.keyboard.insertText('ß');
    await expect(name).toHaveValue('hiß');
    await name.blur();
    await expect(name).not.toBeFocused();
    await expect(page.locator('#log')).toHaveText('keydownh input keydowni input input blur');
  });

  test('locators joined', async ({ page }) => {
    await expect(page.locator('#nobody').or(page.locator('#save'))).toHaveText('Save');
    await expect(page.locator('li').and(page.locator('.fruit'))).toHaveText(['Apple', 'Pear ripe']);
  });

  test('values', () => {
    expect(0).toBeFalsy();
    expect('a').not.toBeFalsy();
    expect(0.1 + 0.2).toBeCloseTo(0.3);
    expect(1.05).not.toBeCloseTo(1);
    expect(1.04).toBeCloseTo(1, 1);
    expect({ a: { b: [1, 2] } }).toHaveProperty('a.b[1]', 2);
    expect({ a: { b: 1 } }).toHaveProperty(['a', 'b']);
    expect({ a: 1 }).not.toHaveProperty('b');
    expect({ a: 1 }).toStrictEqual({ a: 1 });
    expect({ a: 1, b: undefined }).toEqual({ a: 1 });
    expect({ a: 1, b: undefined }).not.toStrictEqual({ a: 1 });
    expect(() => { throw new Error('too late'); }).toThrowError('late');
  });

  test('listeners', async ({ page }) => {
    const heard: string[] = [];
    const listen = (message: { text(): string }) => heard.push(message.text());
    page.addListener('console', listen);
    await page.evaluate(() => console.log('one'));
    page.removeListener('console', listen);
    await page.evaluate(() => console.log('two'));
    page.on('console', listen);
    await page.evaluate(() => console.log('three'));
    page.off('console', listen);
    await page.evaluate(() => console.log('four'));
    page.on('console', listen);
    await page.removeAllListeners('console');
    await page.evaluate(() => console.log('five'));
    expect(heard).toEqual(['one', 'three']);
  });

  test('a dialog is dismissed', async ({ page }) => {
    page.once('dialog', (dialog) => dialog.dismiss());
    expect(await page.evaluate(() => confirm('Sure?'))).toBe(false);
  });

  test('time limits for a page', async ({ page }) => {
    page.setDefaultNavigationTimeout(1000);
    page.setDefaultTimeout(100);
    const began = Date.now();
    const failure = await page.locator('#nobody').click().catch((error) => error);
    expect(failure.name).toBe('TimeoutError');
    expect(Date.now() - began).toBeLessThan(3000);
  });
});

test('requests go on, and say what they carry', async ({ page, request }) => {
  await page.goto('/network');
  await page.route('**/api/echo?*', (route) => route.continue({ headers: { ...route.request().headers(), 'x-more': 'yes' } }));
  const waiting = page.waitForResponse('**/api/echo?*');
  await page.locator('#go').click();
  const response = await waiting;
  expect(response.request().postDataBuffer()?.toString()).toBe('{"a":1}');
  expect(await response.headerValue('content-type')).toBe('application/json');
  expect(await response.headerValue('x-nothing')).toBeNull();
  const head = await request.head('/network');
  expect([head.status(), (await head.body()).length]).toEqual([200, 0]);
  expect(head.headersArray().some(({ name }) => name.toLowerCase() === 'content-type')).toBe(true);
});
