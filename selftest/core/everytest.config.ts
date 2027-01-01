import { defineConfig } from 'everytest';

export default defineConfig({
  testIgnore: 'suites/**',
  outputDir: '.everytest/results',
  snapshotPathTemplate: 'expected/{arg}{ext}',
  timeout: 120_000,
  fullyParallel: true,
  workers: 4,
});
