import { defineConfig } from 'everytest';

export default defineConfig({
  testDir: '.',
  testMatch: '*.spec.ts',
  outputDir: '.everytest/results',
  timeout: 60_000,
  fullyParallel: true,
  workers: 2,
});
