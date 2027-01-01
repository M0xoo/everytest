import { test, expect } from '@playwright/test';

test('carries every kind of value both ways', async ({ page }) => {
  await page.goto('/');
  const loop: any = { name: 'loop' };
  loop.self = loop;
  const values: any[] = [
    undefined, null, 0, -0, NaN, Infinity, -Infinity, 'a', true, 12n, new Date(5), /a+/gi, new URL('http://a.test/b'), [1, [undefined, , 2]],
    { a: undefined, b: { c: [null] }, $: 'x' }, new Uint8Array([1, 2]), new Error('oh'),
  ];
  for (const value of values) expect(await page.evaluate((v) => v, value)).toEqual(value);
  expect(await page.evaluate(([v]) => [Object.is(v, -0), v instanceof Array], [-0])).toEqual([true, false]);
  const back = await page.evaluate((v) => [v.self === v, v], loop);
  expect(back[0]).toBe(true);
  expect(back[1].self).toBe(back[1]);
  expect(await page.evaluate(() => [document.body, document, window, Object.assign(() => 1, {})])).toEqual(['ref: <Node>', 'ref: <Document>', 'ref: <Window>', undefined]);
  expect(await page.evaluate(() => {})).toBeUndefined();
});
test('takes functions, methods and expressions', async ({ page }) => {
  await page.goto('/');
  const api = { title() { return document.title; }, async later(n: number) { return n + 1; } };
  expect(await page.evaluate(api.title)).toBe('Conformance');
  expect(await page.evaluate(api.later, 1)).toBe(2);
  expect(await page.evaluate(function (n) { return n * 2; }, 4)).toBe(8);
  expect(await page.evaluate('1 + 1')).toBe(2);
  expect(await page.evaluate('() => document.title')).toBeUndefined();
  expect(await page.evaluate(';(() => { document.title = "Scripted"; })();')).toBeUndefined();
  expect(await page.evaluate('const half = 4; half * 2')).toBe(8);
  await expect(page).toHaveTitle('Scripted');
  await expect(page.evaluate(() => { throw new TypeError('no such luck'); })).rejects.toThrow(/no such luck/);
});
test('evaluates on elements', async ({ page }) => {
  await page.goto('/form');
  expect(await page.locator('#colour').evaluate((element: HTMLSelectElement, extra) => element.options.length + extra, 10)).toBe(12);
  expect(await page.locator('li').evaluateAll((items, from) => items.slice(from).map((item) => item.textContent), 1)).toEqual(['Two', 'Three']);
  expect(await page.locator('.none').evaluateAll((items) => items.length)).toBe(0);
  expect(await page.$eval('li', (item) => item.textContent)).toBe('One');
  expect(await page.$$eval('li', (items) => items.length)).toBe(3);
  await page.locator('#who').evaluate((input: any) => { input.mine = 7; });
  expect(await page.evaluate(() => (document.querySelector('#who') as any).mine)).toBe(7);
  await expect(page.locator('li').evaluate(() => 1)).rejects.toThrow(/strict mode|resolved to 3/);
  await expect(page.locator('.none').evaluate(() => 1, null, { timeout: 100 })).rejects.toThrow();
});
test('waits for a function', async ({ page }) => {
  await page.goto('/');
  const text = await page.waitForFunction((want) => document.querySelector('#late')?.textContent === want && [want], 'arrived');
  expect(await text.jsonValue()).toEqual(['arrived']);
  await page.waitForFunction('document.title', null, { polling: 10 });
  await expect(page.waitForFunction(() => false, null, { timeout: 100 })).rejects.toThrow();
  await page.evaluate(() => { setTimeout(() => { location.href = '/form'; }, 30); });
  await page.waitForFunction(() => location.pathname === '/form');
});
test('runs scripts before the page', async ({ page, context }) => {
  await context.addInitScript(() => { (window as any).order = ['context']; });
  await page.addInitScript((name) => { (window as any).order.push(name); }, 'page');
  await page.addInitScript({ content: 'window.order.push("content")' });
  await page.goto('/form');
  expect(await page.evaluate(() => (window as any).order)).toEqual(['context', 'page', 'content']);
  const other = await context.newPage();
  await other.goto('/form');
  expect(await other.evaluate(() => (window as any).order)).toEqual(['context']);
});
test('init scripts do not outlive their test', async ({ page }) => {
  await page.goto('/form');
  expect(await page.evaluate(() => (window as any).order)).toBeUndefined();
});
test('adds styles and scripts', async ({ page }) => {
  await page.goto('/form');
  await page.addStyleTag({ content: '#who { display: none }' });
  await expect(page.locator('#who')).toBeHidden();
  await page.addScriptTag({ content: 'window.added = 3' });
  expect(await page.evaluate(() => (window as any).added)).toBe(3);
  await expect(page.addScriptTag({ url: '/api/none' })).rejects.toThrow();
});
