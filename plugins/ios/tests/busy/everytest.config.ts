import { defineConfig } from 'everytest';

export default defineConfig({
  outputDir: '.everytest/results',
  timeout: 600_000,
  use: { iosOptions: { app: '../../../../examples/ios/app/build/Shopping.app' } },
});
