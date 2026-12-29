import { defineConfig } from '@playwright/test';

export default defineConfig({ testDir: 'own', timeout: 30_000, fullyParallel: true });
