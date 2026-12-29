import { defineConfig } from 'everytest';

export default defineConfig({
  testMatch: '*.spec.ts',
  outputDir: '.everytest/results',
  timeout: 60_000,
  fullyParallel: true,
});
