import assert from 'node:assert/strict';
import { By } from 'selenium-webdriver';
import { add, driver, seesCount, seesTitles, useTodos } from './todos.js';

describe('adding', () => {
  useTodos();

  it('adds a todo', async () => {
    await add('Buy milk');
    await seesTitles('Buy milk');
    assert.equal(await driver.findElement(By.css('.new-todo')).getAttribute('value'), '');
    await seesCount('1 item left');
  });

  it('adds three todos', async () => {
    await add('Buy milk', 'Walk the dog', 'Read a book');
    await seesTitles('Buy milk', 'Walk the dog', 'Read a book');
    await seesCount('3 items left');
  });

  it('trims spaces', async () => {
    await add('   Buy milk   ');
    await seesTitles('Buy milk');
  });
});
