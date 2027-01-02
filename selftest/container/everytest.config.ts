import { defineConfig } from 'everytest';

export default defineConfig({ testMatch: '*.spec.ts', outputDir: '.everytest/results', timeout: 240_000, workers: 1 });
