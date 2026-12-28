import { $, $$, browser, expect } from '@wdio/globals';

// A new session for every test takes longer; the app keeps all it knows in the storage and in the address.
export async function open() {
  await browser.url('/');
  await browser.execute(() => localStorage.clear());
  await browser.url('about:blank');
  await browser.url('/');
}

export async function add(...titles) {
  for (const title of titles) {
    await $('.new-todo').setValue(title);
    await browser.keys('Enter');
  }
}

export const item = (title) => $(`//li[@data-testid="todo-item"][contains(., "${title}")]`);

export async function seesTitles(...titles) {
  await expect($$('.todo-list li')).toBeElementsArrayOfSize(titles.length);
  if (titles.length) await expect($$('.todo-list li')).toHaveText(titles);
}

export const seesCount = (text) => expect($('.todo-count')).toHaveText(text);

/** Clearing the field first leaves it, which ends the edit in this app. */
export async function retype(text) {
  await $('.edit').click();
  await browser.keys(['Control', 'a']);
  await browser.keys(['Backspace', ...text]);
}
