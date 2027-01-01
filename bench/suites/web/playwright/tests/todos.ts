import { test as base, type Page } from '@playwright/test';

export { expect } from '@playwright/test';

export class Todos {
  readonly input;
  readonly items;
  readonly count;

  constructor(readonly page: Page) {
    this.input = page.getByPlaceholder('What needs to be done?');
    this.items = page.getByTestId('todo-item');
    this.count = page.getByTestId('todo-count');
  }

  async add(...titles: string[]) {
    for (const title of titles) {
      await this.input.fill(title);
      await this.input.press('Enter');
    }
  }

  item(title: string) {
    return this.items.filter({ hasText: title });
  }
}

export const test = base.extend<{ todos: Todos }>({
  todos: async ({ page }, use) => {
    await page.goto('/');
    await use(new Todos(page));
  },
});
