import { defineConfig } from 'everytest';

export default defineConfig({
  testMatch: ['studio.spec.ts', 'team.spec.ts'],
  outputDir: '.everytest/results',
  timeout: 60_000,
  expect: { timeout: 20_000 },
});
