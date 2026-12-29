import { defineConfig } from 'everytest';

export default defineConfig({
  testDir: '.',
  testIgnore: 'suites/**',
  outputDir: '.everytest/results',
  timeout: 120_000,
  fullyParallel: true,
  workers: 2,
});
