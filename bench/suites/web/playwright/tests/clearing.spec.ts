import { expect, test } from './todos';

test.beforeEach(({ todos }) => todos.add('Buy milk', 'Walk the dog', 'Read a book'));

test('deletes a todo', async ({ todos }) => {
  await todos.item('Walk the dog').hover();
  await todos.item('Walk the dog').getByLabel('Delete').click();
  await expect(todos.items).toHaveText(['Buy milk', 'Read a book']);
  await expect(todos.count).toHaveText('2 items left');
});

test('clears the completed todos', async ({ todos }) => {
  await todos.item('Buy milk').getByLabel('Toggle Todo').check();
  await todos.page.getByRole('button', { name: 'Clear completed' }).click();
  await expect(todos.items).toHaveText(['Walk the dog', 'Read a book']);
});

test('shows only the active todos', async ({ todos }) => {
  await todos.item('Buy milk').getByLabel('Toggle Todo').check();
  await todos.page.getByRole('link', { name: 'Active' }).click();
  await expect(todos.items).toHaveText(['Walk the dog', 'Read a book']);
  await expect(todos.page).toHaveURL(/#\/active$/);
});
