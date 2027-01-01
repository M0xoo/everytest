import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  timeout: 120_000,
  fullyParallel: true,
  workers: process.env.CI ? '100%' : undefined,
});
