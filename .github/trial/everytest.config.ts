import { defineConfig } from 'everytest';

export default defineConfig({ testDir: '.', timeout: 20_000, fullyParallel: true, use: { screenshot: 'on', video: 'on' } });
