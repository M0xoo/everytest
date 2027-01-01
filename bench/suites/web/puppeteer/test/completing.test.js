import { add, clickIn, page, seesClasses, seesCount, useTodos } from './todos.js';

describe('completing', () => {
  useTodos();
  beforeEach(() => add('Buy milk', 'Walk the dog', 'Read a book'));

  it('completes a todo', async () => {
    await clickIn('Walk the dog', '.toggle');
    await seesClasses('', 'completed', '');
    await seesCount('2 items left');
  });

  it('completes all todos', async () => {
    await page.locator('label[for="toggle-all"]').click();
    await seesClasses('completed', 'completed', 'completed');
    await seesCount('0 items left');
  });

  it('opens a completed todo again', async () => {
    await clickIn('Walk the dog', '.toggle');
    await seesCount('2 items left');
    await clickIn('Walk the dog', '.toggle');
    await seesCount('3 items left');
  });
});
