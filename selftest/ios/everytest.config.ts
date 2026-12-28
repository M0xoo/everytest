import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  // Xcode builds the helper in the first one
  timeout: 600_000,
  workers: 1,
});
