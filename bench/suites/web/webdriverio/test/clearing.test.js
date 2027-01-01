import { $, browser, expect } from '@wdio/globals';
import { add, item, open, seesCount, seesTitles } from './todos.js';

describe('clearing', () => {
  beforeEach(async () => {
    await open();
    await add('Buy milk', 'Walk the dog', 'Read a book');
  });

  it('deletes a todo', async () => {
    await item('Walk the dog').moveTo();
    await item('Walk the dog').$('.destroy').click();
    await seesTitles('Buy milk', 'Read a book');
    await seesCount('2 items left');
  });

  it('clears the completed todos', async () => {
    await item('Buy milk').$('.toggle').click();
    await $('.clear-completed').click();
    await seesTitles('Walk the dog', 'Read a book');
  });

  it('shows only the active todos', async () => {
    await item('Buy milk').$('.toggle').click();
    await $('a[href="#/active"]').click();
    await seesTitles('Walk the dog', 'Read a book');
    await expect(browser).toHaveUrl(/#\/active$/);
  });
});
