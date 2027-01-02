import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
  testDir: './tests',
  timeout: 4_000,
  expect: { timeout: 500 },
  retries: 1,
  workers: 3,
  reporter: 'json',
  globalSetup: './global-setup.ts',
  webServer: { command: 'node server.mjs', port: 4197, reuseExistingServer: !!process.env.SHARED_APP },
  use: { baseURL: 'http://127.0.0.1:4197', ...devices[process.env.COMPARED_DEVICE ?? 'Desktop Chrome'] },
  projects: [
    { name: 'setup', testMatch: /.*\.setup\.ts/ },
    { name: 'app', testMatch: /.*\.spec\.(ts|mjs)/, dependencies: ['setup'] },
  ],
});
