import assert from 'node:assert/strict';
import puppeteer from 'puppeteer-core';

let browser;
let context;
export let page;

export function useTodos() {
  before(async () => {
    browser = await puppeteer.launch({ executablePath: process.env.BROWSER, headless: 'shell', args: ['--no-sandbox'] });
  });
  beforeEach(async () => {
    context = await browser.createBrowserContext();
    page = await context.newPage();
    await page.goto('http://127.0.0.1:4199/');
  });
  afterEach(() => context.close());
  after(() => browser.close());
}

export async function add(...titles) {
  for (const title of titles) {
    await page.locator('.new-todo').fill(title);
    await page.keyboard.press('Enter');
  }
}

/** Waits until something about the page is so, and says what it was instead if that never happens. */
async function eventually(read, expected) {
  await page.waitForFunction(
    (source, wanted) => JSON.stringify(new Function(`return (${source})()`)()) === wanted,
    { timeout: 5000 }, read.toString(), JSON.stringify(expected),
  ).catch(() => {});
  assert.deepEqual(await page.evaluate(read), expected);
}
export const seesTitles = (...titles) => eventually(() => [...document.querySelectorAll('.todo-list li')].map((item) => item.textContent), titles);
export const seesClasses = (...classes) => eventually(() => [...document.querySelectorAll('.todo-list li')].map((item) => item.className), classes);
export const seesCount = (text) => eventually(() => document.querySelector('.todo-count')?.textContent, text);

/** Clicks something in the row of a todo, as a person would: with the pointer over the row. */
export async function clickIn(title, selector) {
  const row = await page.waitForSelector(`::-p-xpath(//li[contains(., "${title}")][@data-testid="todo-item"])`);
  await row.hover();
  await (await row.$(selector)).click();
}
