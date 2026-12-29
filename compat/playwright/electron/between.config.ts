import { defineConfig } from '@playwright/test';

export default defineConfig({ testDir: '.', testMatch: 'between.spec.ts', timeout: 30_000, fullyParallel: true });
