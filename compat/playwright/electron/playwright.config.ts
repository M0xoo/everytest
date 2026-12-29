import { defineConfig } from '@playwright/test';

export default defineConfig({ testDir: '.', testIgnore: 'between.spec.ts', timeout: 30_000, fullyParallel: true, workers: 1 });
