import assert from 'node:assert/strict';
import { add, page, seesTitles, useTodos } from './todos.js';

describe('editing', () => {
  useTodos();
  beforeEach(async () => {
    await add('Buy milk');
    await page.locator('.todo-list li label').click({ count: 2 });
  });

  it('edits a todo', async () => {
    assert.equal(await page.$eval('.edit', (input) => input.value), 'Buy milk');
    await page.locator('.edit').fill('Buy oat milk');
    await page.keyboard.press('Enter');
    await seesTitles('Buy oat milk');
  });

  it('cancels an edit', async () => {
    await page.locator('.edit').fill('Buy oat milk');
    await page.keyboard.press('Escape');
    await page.waitForSelector('.edit', { hidden: true });
    await seesTitles('Buy milk');
  });

  it('removes a todo edited to nothing', async () => {
    // fill('') does not tell the page that the field changed
    await page.locator('.edit').click({ count: 3 });
    await page.keyboard.press('Backspace');
    await page.keyboard.press('Enter');
    await seesTitles();
  });
});
