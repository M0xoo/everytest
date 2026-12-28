import { defineConfig } from '@playwright/test';

export default defineConfig({ timeout: 30_000, fullyParallel: true, workers: 1 });
