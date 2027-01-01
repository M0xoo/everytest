import type { Page } from '@playwright/test';
import { greeting } from '~greeting';

export class Start {
  constructor(private readonly page: Page) {}

  async open(name: string) {
    await this.page.setContent(`<h1>${greeting} ${name}</h1>`);
  }

  get title() {
    return this.page.getByRole('heading');
  }
}
