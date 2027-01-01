import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  timeout: 15_000,
  fullyParallel: true,
  use: { baseURL: 'http://127.0.0.1:4199' },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
});
