import { $, $$, expect } from '@wdio/globals';
import { add, item, open, seesCount } from './todos.js';

describe('completing', () => {
  beforeEach(async () => {
    await open();
    await add('Buy milk', 'Walk the dog', 'Read a book');
  });

  it('completes a todo', async () => {
    await item('Walk the dog').$('.toggle').click();
    await expect(item('Walk the dog')).toHaveElementClass('completed');
    await seesCount('2 items left');
  });

  it('completes all todos', async () => {
    await $('label[for="toggle-all"]').click();
    await expect($$('.todo-list li.completed')).toBeElementsArrayOfSize(3);
    await seesCount('0 items left');
  });

  it('opens a completed todo again', async () => {
    await item('Walk the dog').$('.toggle').click();
    await seesCount('2 items left');
    await item('Walk the dog').$('.toggle').click();
    await seesCount('3 items left');
  });
});
