import { defineConfig } from 'everytest';

export default defineConfig({
  timeout: 5_000,
  use: { baseURL: 'http://localhost:4310' },
  webServer: { command: 'python3 -m http.server 4310 2>/dev/null', url: 'http://localhost:4310' },
});
