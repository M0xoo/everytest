import { expect, test } from './todos';

test.beforeEach(async ({ todos }) => {
  await todos.add('Buy milk');
  await todos.page.getByTestId('todo-title').dblclick();
});

test('edits a todo', async ({ todos }) => {
  const edit = todos.page.getByLabel('Edit');
  await expect(edit).toHaveValue('Buy milk');
  await edit.fill('Buy oat milk');
  await edit.press('Enter');
  await expect(todos.items).toHaveText(['Buy oat milk']);
});

test('cancels an edit', async ({ todos }) => {
  const edit = todos.page.getByLabel('Edit');
  await edit.fill('Buy oat milk');
  await edit.press('Escape');
  await expect(edit).toBeHidden();
  await expect(todos.items).toHaveText(['Buy milk']);
});

test('removes a todo edited to nothing', async ({ todos }) => {
  const edit = todos.page.getByLabel('Edit');
  await edit.fill('');
  await edit.press('Enter');
  await expect(todos.items).toHaveCount(0);
});
