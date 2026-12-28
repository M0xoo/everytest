import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: 'tests',
  retries: 1,
  projects: [{ name: 'one' }, { name: 'two', timeout: 20_000, testMatch: /shared/ }],
});
