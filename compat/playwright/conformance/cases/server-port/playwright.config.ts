import { defineConfig } from '@playwright/test';

export default defineConfig({ webServer: { command: 'node server.mjs', port: 4312 } });
