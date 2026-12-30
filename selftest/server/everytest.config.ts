import { defineConfig } from 'everytest';
import type { Shape } from './team';

export default defineConfig<{}, { shape: Shape }>({
  testMatch: '*.spec.ts',
  outputDir: '.everytest/results',
  timeout: 60_000,
  fullyParallel: true,
  projects: [{ name: 'server' }, { name: 'calls', testIgnore: 'cloud.spec.ts', use: { shape: 'calls' } }],
});
