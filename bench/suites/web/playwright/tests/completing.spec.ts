import { expect, test } from './todos';

test.beforeEach(({ todos }) => todos.add('Buy milk', 'Walk the dog', 'Read a book'));

test('completes a todo', async ({ todos }) => {
  await todos.item('Walk the dog').getByLabel('Toggle Todo').check();
  await expect(todos.item('Walk the dog')).toHaveClass('completed');
  await expect(todos.count).toHaveText('2 items left');
});

test('completes all todos', async ({ todos }) => {
  await todos.page.getByLabel('Mark all as complete').click();
  await expect(todos.items).toHaveClass(['completed', 'completed', 'completed']);
  await expect(todos.count).toHaveText('0 items left');
});

test('opens a completed todo again', async ({ todos }) => {
  const toggle = todos.item('Walk the dog').getByLabel('Toggle Todo');
  await toggle.check();
  await expect(todos.count).toHaveText('2 items left');
  await toggle.uncheck();
  await expect(todos.count).toHaveText('3 items left');
});
