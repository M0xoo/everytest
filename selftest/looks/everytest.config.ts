import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  timeout: 120_000,
  fullyParallel: true,
  // They also wait for pages to be still.
  workers: process.env.CI ? '150%' : undefined,
});
