import { defineConfig } from '@playwright/test';

process.env.GREETING = 'hello from the config';

export default defineConfig({
  webServer: { command: 'node server.mjs', wait: { stdout: /listening on port (?<chosen_port>\d+)/i } },
  use: { baseURL: `http://localhost:${process.env.CHOSEN_PORT}` },
});
