import { defineConfig } from 'everytest';

export default defineConfig({
  testDir: '.',
  testIgnore: 'suites/**',
  outputDir: '.everytest/results',
  timeout: 120_000,
  // One test tells what is on the screen, and that must not be the app of another.
  workers: 1,
});
