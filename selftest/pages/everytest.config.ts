import { defineConfig } from 'everytest';

export default defineConfig({
  testDir: '.',
  testMatch: '*.spec.ts',
  // The tests of the shop in the pictures, which are run by a test here.
  testIgnore: 'tinmug/**',
  outputDir: '.everytest/results',
  timeout: 60_000,
  fullyParallel: true,
});
