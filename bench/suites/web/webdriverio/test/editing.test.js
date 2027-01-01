import { $, browser, expect } from '@wdio/globals';
import { add, open, retype, seesTitles } from './todos.js';

describe('editing', () => {
  beforeEach(async () => {
    await open();
    await add('Buy milk');
    await $('.todo-list li label').doubleClick();
  });

  it('edits a todo', async () => {
    await expect($('.edit')).toHaveValue('Buy milk');
    await retype('Buy oat milk');
    await browser.keys('Enter');
    await seesTitles('Buy oat milk');
  });

  it('cancels an edit', async () => {
    await retype('Buy oat milk');
    await browser.keys('Escape');
    await expect($('.edit')).not.toBeDisplayed();
    await seesTitles('Buy milk');
  });

  it('removes a todo edited to nothing', async () => {
    await retype('');
    await browser.keys('Enter');
    await seesTitles();
  });
});
