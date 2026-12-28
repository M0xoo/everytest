import { defineConfig } from 'everytest';

export default defineConfig({
  testIgnore: 'inner/**',
  outputDir: '.everytest/results',
  timeout: 60_000,
});
