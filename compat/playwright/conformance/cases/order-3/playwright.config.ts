import { defineConfig } from '@playwright/test';

export default defineConfig({ testDir: 'tests', workers: 1, shard: { current: 1, total: 2 } });
