import { expect, type Page } from '@playwright/test';

/** What somebody does with the list in one go: about as much as an ordinary end-to-end test. */
export async function day(page: Page, name: string) {
  const entry = page.getByRole('textbox', { name: 'What needs to be done?' });
  const item = (text: string) => page.getByRole('listitem').filter({ hasText: text });
  await page.goto('http://127.0.0.1:4199');
  for (let hour = 8; hour < 14; hour++) {
    const todos = ['call', 'write', 'buy', 'read'].map((what) => `${what} ${name} at ${hour}`);
    for (const todo of todos) {
      await entry.fill(todo);
      await entry.press('Enter');
      await expect(item(todo)).toBeVisible();
    }
    await expect(page.getByText('4 items left')).toBeVisible();

    await item(todos[0]).getByTestId('todo-title').dblclick();
    await page.getByRole('textbox', { name: 'Edit' }).fill(`${todos[0]} again`);
    await page.getByRole('textbox', { name: 'Edit' }).press('Enter');
    await expect(page.getByText(`${todos[0]} again`)).toBeVisible();

    for (const todo of todos.slice(1, 3)) await item(todo).getByLabel('Toggle Todo').click();
    await expect(page.getByText('2 items left')).toBeVisible();
    await page.getByRole('link', { name: 'Active' }).click();
    await expect(page.getByTestId('todo-title')).toHaveCount(2);
    await page.getByRole('link', { name: 'Completed' }).click();
    await expect(page.getByTestId('todo-title')).toHaveText(todos.slice(1, 3));
    await page.getByRole('link', { name: 'All' }).click();
    await expect(page.getByTestId('todo-title')).toHaveCount(4);

    await page.getByLabel('Mark all as complete').click();
    await expect(page.getByText('0 items left')).toBeVisible();
    await page.getByRole('button', { name: 'Clear completed' }).click();
    await expect(page.getByTestId('todo-title')).toHaveCount(0);
  }
}
