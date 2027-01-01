import { expect, test } from './todos';

test('adds a todo', async ({ todos }) => {
  await todos.add('Buy milk');
  await expect(todos.items).toHaveText(['Buy milk']);
  await expect(todos.input).toHaveValue('');
  await expect(todos.count).toHaveText('1 item left');
});

test('adds three todos', async ({ todos }) => {
  await todos.add('Buy milk', 'Walk the dog', 'Read a book');
  await expect(todos.items).toHaveText(['Buy milk', 'Walk the dog', 'Read a book']);
  await expect(todos.count).toHaveText('3 items left');
});

test('trims spaces', async ({ todos }) => {
  await todos.add('   Buy milk   ');
  await expect(todos.page.getByTestId('todo-title')).toHaveText('Buy milk');
});
