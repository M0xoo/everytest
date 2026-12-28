import { test, expect } from '@playwright/test';

test('holds values of the page', async ({ page }) => {
  await page.goto('/form');
  const items = await page.evaluateHandle(() => [...document.querySelectorAll('li')]);
  expect(await items.evaluate((list, extra) => list.length + extra, 10)).toBe(13);
  expect(await page.evaluate((list) => list[0].textContent, items)).toBe('One');
  expect(await page.evaluate(({ list, at }) => list[at].textContent, { list: items, at: 1 })).toBe('Two');
  const second = (await items.getProperty('1')).asElement()!;
  expect(await second.textContent()).toBe('Two');
  expect(items.asElement()).toBe(null);
  await items.dispose();

  const map = await page.evaluateHandle(() => ({ a: 1, b: [2, 'three'] }));
  expect(await map.jsonValue()).toEqual({ a: 1, b: [2, 'three'] });
  const number = await page.evaluateHandle(() => 7);
  expect(await number.jsonValue()).toBe(7);
  expect(await number.evaluate((value, more) => value + more, 1)).toBe(8);
});

test('holds elements', async ({ page }) => {
  await page.goto('/form');
  const name = await page.locator('#who').elementHandle();
  await name!.fill('Ada');
  expect(await name!.inputValue()).toBe('Ada');
  expect(await name!.getAttribute('id')).toBe('who');
  const button = (await page.$('button'))!;
  expect(await button.innerText()).toBe('Send');
  await button.click();
  await expect(page.locator('#done')).toHaveText('Hello Ada?');
  expect(await page.$('#nothing')).toBeNull();
  const items = await page.$$('li');
  expect(items.length).toBe(3);
  expect(await items[2].isVisible()).toBe(false);
  const list = (await page.waitForSelector('ul'))!;
  expect(await (await list.$('li'))!.textContent()).toBe('One');
  expect((await list.$$('li')).length).toBe(3);
  expect(await list.$eval('li', (item) => item.textContent)).toBe('One');
  expect(await list.$$eval('li', (items) => items.length)).toBe(3);
  expect((await list.boundingBox())!.width).toBeGreaterThan(10);
  expect(await list.evaluate((element, name) => element.nodeName === name, 'UL')).toBe(true);
  expect(await page.waitForSelector('#nothing', { state: 'detached' })).toBeNull();
});

test('knows the same element again', async ({ page }) => {
  await page.goto('/form');
  const before = await page.locator('#who').elementHandle();
  const same = () => page.evaluate((element) => element === document.querySelector('#who'), before);
  expect(await same()).toBe(true);
  await page.evaluate(() => (document.querySelector('form')!.innerHTML = '<input id="who">'));
  expect(await same()).toBe(false);
});

test('waits for a value', async ({ page }) => {
  await page.goto('/');
  const late = await page.waitForFunction((id) => document.getElementById(id)!.textContent, 'late');
  expect(await late.jsonValue()).toBe('arrived');
  const element = await page.waitForFunction(() => document.querySelector('h1'));
  expect(await element.asElement()!.textContent()).toBe('Home');
});

test('goes from an element to its frame', async ({ page }) => {
  await page.goto('/frames');
  const owner = await page.waitForSelector('iframe[name=form]');
  const frame = (await owner.contentFrame())!;
  await frame.waitForSelector('form');
  expect(frame.name()).toBe('form');
  const field = (await frame.$('#who'))!;
  expect(await field.ownerFrame()).toBe(frame);
  await field.fill('Grace');
  expect(await frame.evaluate((field) => (field as HTMLInputElement).value, field)).toBe('Grace');
  expect(await (await page.$('#outside'))!.contentFrame()).toBeNull();
});

test('fails for an element that is gone', async ({ page }) => {
  test.fail();
  await page.goto('/form');
  const button = (await page.$('button'))!;
  await page.evaluate(() => document.querySelector('form')!.remove());
  await button.click({ timeout: 500 });
});

test('tells null from undefined', async ({ page }) => {
  const handle = await page.evaluateHandle(() => ({ nothing: null, missing: undefined }));
  expect(await page.evaluate(() => null)).toBeNull();
  expect(await page.evaluate(() => undefined)).toBeUndefined();
  expect(await handle.evaluate((found) => found.nothing)).toBeNull();
  expect(await handle.evaluate((found) => found.missing)).toBeUndefined();
  expect(await page.locator('body').evaluate(() => null)).toBeNull();
});

test('several handles, their state, and the kind of browser', async ({ page, browser }) => {
  await page.setContent('<li>One</li><li>Two</li><button>Save</button>');
  expect(await page.locator('li').elementHandles()).toHaveLength(2);
  const save = await page.locator('button').elementHandle();
  await save?.waitForElementState('enabled');
  expect(browser.browserType().name()).toBe('chromium');
});
