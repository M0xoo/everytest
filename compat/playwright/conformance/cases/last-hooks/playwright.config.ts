import { defineConfig } from '@playwright/test';

export default defineConfig({ testDir: 'tests', timeout: 1500, workers: 1 });
