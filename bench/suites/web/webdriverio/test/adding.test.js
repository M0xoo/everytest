import { $, expect } from '@wdio/globals';
import { add, open, seesCount, seesTitles } from './todos.js';

describe('adding', () => {
  beforeEach(open);

  it('adds a todo', async () => {
    await add('Buy milk');
    await seesTitles('Buy milk');
    await expect($('.new-todo')).toHaveValue('');
    await seesCount('1 item left');
  });

  it('adds three todos', async () => {
    await add('Buy milk', 'Walk the dog', 'Read a book');
    await seesTitles('Buy milk', 'Walk the dog', 'Read a book');
    await seesCount('3 items left');
  });

  it('trims spaces', async () => {
    await add('   Buy milk   ');
    await expect($('.todo-list li label')).toHaveText('Buy milk', { trim: false });
  });
});
