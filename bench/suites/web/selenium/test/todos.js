import assert from 'node:assert/strict';
import { Builder, By, Key, until } from 'selenium-webdriver';
import { Options, ServiceBuilder } from 'selenium-webdriver/chrome.js';

export let driver;
const WAIT = 5000;

export function useTodos() {
  before(async () => {
    const options = new Options().addArguments('--headless', '--no-sandbox', '--window-size=1280,720');
    options.setChromeBinaryPath(process.env.BROWSER);
    driver = await new Builder().forBrowser('chrome').setChromeOptions(options)
      .setChromeService(new ServiceBuilder(process.env.CHROMEDRIVER_PATH)).build();
    await driver.get('http://127.0.0.1:4199/');
  });
  // A new browser for every test takes longer; the app keeps all it knows in the storage and in the address.
  beforeEach(async () => {
    await driver.get('http://127.0.0.1:4199/empty');
    await driver.executeScript('localStorage.clear()');
    await driver.get('http://127.0.0.1:4199/');
  });
  after(() => driver.quit());
}

export async function add(...titles) {
  const input = await driver.wait(until.elementLocated(By.css('.new-todo')), WAIT);
  for (const title of titles) await input.sendKeys(title, Key.ENTER);
}

async function eventually(read, expected) {
  await driver.wait(async () => JSON.stringify(await read()) === JSON.stringify(expected), WAIT).catch(() => {});
  assert.deepEqual(await read(), expected);
}
const all = (what) => driver.executeScript(`return [...document.querySelectorAll('.todo-list li')].map((item) => item.${what})`);
export const seesTitles = (...titles) => eventually(() => all('textContent'), titles);
export const seesClasses = (...classes) => eventually(() => all('className'), classes);
export const seesCount = (text) => eventually(() => driver.findElement(By.css('.todo-count')).getText(), text);

/** Clicks something in the row of a todo, as a person would: with the pointer over the row. */
export async function clickIn(title, selector) {
  const row = await driver.findElement(By.xpath(`//li[@data-testid="todo-item"][contains(., "${title}")]`));
  await driver.actions().move({ origin: row }).perform();
  await row.findElement(By.css(selector)).click();
}

/** Selenium's clear() leaves the field, which ends the edit in this app. */
export async function retype(selector, text) {
  const field = await driver.findElement(By.css(selector));
  await field.sendKeys(Key.chord(Key.CONTROL, 'a'), Key.BACK_SPACE, text);
  return field;
}
