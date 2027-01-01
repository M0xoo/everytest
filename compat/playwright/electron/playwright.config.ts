import { defineConfig } from '@playwright/test';

export default defineConfig({ testDir: '.', testIgnore: 'own/**', timeout: 30_000, fullyParallel: true, workers: 1 });
