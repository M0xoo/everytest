import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  timeout: 120_000,
  // Times are measured here, so nothing else runs at the same time.
  workers: 1,
});
