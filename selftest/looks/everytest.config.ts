import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  timeout: 60_000,
  fullyParallel: true,
});
