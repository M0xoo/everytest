import { defineConfig } from 'everytest';

// One worker, so that what the server hears comes in the same order everywhere.
export default defineConfig({
  timeout: 20_000,
  workers: 1,
  webServer: { command: 'node server.mjs', url: 'http://127.0.0.1:4327', reuseExistingServer: !!process.env.SHARED_APP },
  use: { baseURL: 'http://127.0.0.1:4327', screenshot: 'on', trace: 'on', video: 'on' },
});
