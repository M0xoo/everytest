import { test as base } from '@playwright/test';
import { Start } from '#pages/start';

export const test = base.extend<{ start: Start }>({
  start: async ({ page }, use) => use(new Start(page)),
});
