import { defineConfig } from '@playwright/test';

const recorded = (name: string, video: any, screenshot: any, trace: any) => ({
  name,
  use: { video, screenshot, trace },
});

export default defineConfig({
  retries: 1,
  workers: 4,
  timeout: 15_000,
  projects: [
    recorded('always', 'on', 'on', 'on'),
    recorded('failures', 'retain-on-failure', 'only-on-failure', 'retain-on-failure'),
    recorded(
      'retries',
      { mode: 'on-first-retry', size: { width: 320, height: 240 } },
      { mode: 'on-first-failure', fullPage: true },
      { mode: 'on-first-retry', screenshots: false },
    ),
  ],
});
