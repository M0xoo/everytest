import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 10_000,
  webServer: { command: 'node server.mjs', url: 'http://localhost:4311/health' },
  use: { baseURL: 'http://localhost:4311', extraHTTPHeaders: { authorization: 'Bearer test-token' } },
});
