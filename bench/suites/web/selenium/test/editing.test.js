import assert from 'node:assert/strict';
import { By, Key, until } from 'selenium-webdriver';
import { add, driver, retype, seesTitles, useTodos } from './todos.js';

describe('editing', () => {
  useTodos();
  beforeEach(async () => {
    await add('Buy milk');
    await driver.actions().doubleClick(await driver.findElement(By.css('.todo-list li label'))).perform();
  });

  it('edits a todo', async () => {
    assert.equal(await driver.findElement(By.css('.edit')).getAttribute('value'), 'Buy milk');
    const edit = await retype('.edit', 'Buy oat milk');
    await edit.sendKeys(Key.ENTER);
    await seesTitles('Buy oat milk');
  });

  it('cancels an edit', async () => {
    const edit = await retype('.edit', 'Buy oat milk');
    await edit.sendKeys(Key.ESCAPE);
    await driver.wait(until.elementIsNotVisible(edit), 5000);
    await seesTitles('Buy milk');
  });

  it('removes a todo edited to nothing', async () => {
    const edit = await retype('.edit', '');
    await edit.sendKeys(Key.ENTER);
    await seesTitles();
  });
});
