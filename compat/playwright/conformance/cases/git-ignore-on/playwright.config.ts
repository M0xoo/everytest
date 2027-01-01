import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  respectGitIgnore: true,
  projects: [{ name: 'left out' }, { name: 'taken', respectGitIgnore: false }],
});
