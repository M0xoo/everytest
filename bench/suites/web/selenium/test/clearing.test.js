import assert from 'node:assert/strict';
import { By } from 'selenium-webdriver';
import { add, clickIn, driver, seesCount, seesTitles, useTodos } from './todos.js';

describe('clearing', () => {
  useTodos();
  beforeEach(() => add('Buy milk', 'Walk the dog', 'Read a book'));

  it('deletes a todo', async () => {
    await clickIn('Walk the dog', '.destroy');
    await seesTitles('Buy milk', 'Read a book');
    await seesCount('2 items left');
  });

  it('clears the completed todos', async () => {
    await clickIn('Buy milk', '.toggle');
    await driver.findElement(By.css('.clear-completed')).click();
    await seesTitles('Walk the dog', 'Read a book');
  });

  it('shows only the active todos', async () => {
    await clickIn('Buy milk', '.toggle');
    await driver.findElement(By.css('a[href="#/active"]')).click();
    await seesTitles('Walk the dog', 'Read a book');
    assert.match(await driver.getCurrentUrl(), /#\/active$/);
  });
});
