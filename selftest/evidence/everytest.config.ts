import { defineConfig } from 'everytest';

export default defineConfig({
  testIgnore: ['inner/**', '.everytest/**'],
  outputDir: '.everytest/results',
  timeout: 60_000,
});
