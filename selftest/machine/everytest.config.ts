import { defineConfig } from 'everytest';

export default defineConfig({
  testDir: '.',
  testIgnore: 'shop/**',
  outputDir: '.everytest/results',
  // The first start loads Linux, and installs Node and a browser there.
  timeout: 400_000,
  // Each looks for machines that are left, and those of a neighbour would be some.
  workers: 1,
});
