import { defineConfig } from '@playwright/test';

export default defineConfig({
  timeout: 15_000,
  fullyParallel: true,
  use: { baseURL: 'http://127.0.0.1:4311', extraHTTPHeaders: { authorization: 'Bearer test-token' } },
});
