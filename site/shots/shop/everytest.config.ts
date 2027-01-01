import { defineConfig } from 'everytest';

export default defineConfig({
  webServer: { command: 'node shop.mjs', url: 'http://127.0.0.1:3000', reuseExistingServer: true },
  use: { baseURL: 'http://127.0.0.1:3000', viewport: process.env.PHONE ? { width: 390, height: 640 } : { width: 1000, height: 680 }, actionTimeout: 1500 },
  expect: { timeout: 1500 },
});
