import { defineConfig, devices } from 'everytest';

export default defineConfig({
  timeout: 10_000,
  fullyParallel: true,
  projects: [
    { name: 'chrome', use: devices['Desktop Chrome'] },
    { name: 'firefox', use: devices['Desktop Firefox'] },
  ],
});
