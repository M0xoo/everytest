import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: 'tests',
  snapshotPathTemplate: '{testDir}/{arg}{ext}',
  reporter: process.env.REPORT ? 'json' : 'list',
  projects: [
    { name: 'setup', testMatch: /.*\.setup\.ts/, teardown: 'cleanup' },
    { name: 'cleanup', testMatch: /.*\.teardown\.ts/ },
    { name: 'signed in', testIgnore: /other/, dependencies: ['setup'] },
    { name: 'other', testMatch: /other\.spec\.ts/ },
  ],
});
