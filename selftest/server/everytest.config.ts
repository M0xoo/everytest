import { defineConfig } from 'everytest';
import { isThere } from './aws';
import type { Shape } from './team';

export default defineConfig<{}, { shape: Shape }>({
  testMatch: '*.spec.ts',
  outputDir: '.everytest/results',
  timeout: 60_000,
  fullyParallel: true,
  projects: [
    { name: 'server', testIgnore: 'microvm.spec.ts' },
    { name: 'calls', testIgnore: ['storage.spec.ts', 'microvm.spec.ts'], use: { shape: 'calls' } },
    // Needs servers that talk like DynamoDB and S3, see aws.ts.
    ...(isThere ? [{ name: 'aws', use: { shape: 'aws' as const } }] : []),
  ],
});
